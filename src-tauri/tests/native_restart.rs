use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::Path;
use std::process::{Child, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// Debug builds of the app load the Vite dev URL. Serve the built renderer
/// there so the native test runs without a separate dev-server process.
/// Both loopback stacks are served because `localhost` may resolve to either.
fn start_static_server() -> Option<Vec<std::thread::JoinHandle<()>>> {
    if !cfg!(debug_assertions) {
        return None;
    }
    let listeners: Vec<TcpListener> = ["127.0.0.1:3000", "[::1]:3000"]
        .iter()
        .filter_map(|address| TcpListener::bind(address).ok())
        .collect();
    if listeners.is_empty() {
        return None;
    }
    let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("dist");
    Some(
        listeners
            .into_iter()
            .map(|listener| serve(listener, root.clone()))
            .collect(),
    )
}

fn serve(listener: TcpListener, root: std::path::PathBuf) -> std::thread::JoinHandle<()> {
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            let root = root.clone();
            std::thread::spawn(move || {
                let mut buffer = [0u8; 8192];
                let read = stream.read(&mut buffer).unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..read]);
                let requested = request.split_whitespace().nth(1).unwrap_or("/");
                let requested = requested
                    .split(['?', '#'])
                    .next()
                    .unwrap_or("/")
                    .trim_start_matches('/');
                let mut file = root.join(requested);
                if requested.is_empty() || !file.is_file() {
                    file = root.join("index.html");
                }
                let body = std::fs::read(&file).unwrap_or_default();
                let mime = match file.extension().and_then(|extension| extension.to_str()) {
                    Some("js") => "text/javascript",
                    Some("css") => "text/css",
                    Some("svg") => "image/svg+xml",
                    Some("json") => "application/json",
                    Some("png") => "image/png",
                    Some("woff2") => "font/woff2",
                    _ => "text/html; charset=utf-8",
                };
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(&body);
            });
        }
    })
}

fn gui_available() -> bool {
    if cfg!(target_os = "linux") {
        std::env::var_os("DISPLAY").is_some()
    } else {
        true
    }
}

fn required() -> bool {
    std::env::var("QUIZ_NATIVE_RESTART_REQUIRED").as_deref() == Ok("1")
}

fn skip(reason: &str) {
    if required() {
        panic!("the native restart test is required on this runner but {reason}");
    }
    eprintln!("SKIPPED: {reason}");
}

#[derive(Debug)]
enum ProcessExit {
    /// The process exited with this status (a signal is reported as None).
    Code(Option<i32>),
    /// The process is gone but its exit code could not be observed.
    TerminatedUnknown,
    TimedOut,
}

#[cfg(unix)]
fn process_alive(pid: u32) -> bool {
    extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    unsafe { kill(pid as i32, 0) == 0 }
}

#[cfg(unix)]
fn terminate(pid: u32) {
    extern "C" {
        fn kill(pid: i32, signal: i32) -> i32;
    }
    unsafe {
        kill(pid as i32, 9);
    }
}

#[cfg(windows)]
mod win32 {
    use std::ffi::c_void;

    #[link(name = "kernel32")]
    extern "system" {
        pub fn OpenProcess(access: u32, inherit: i32, pid: u32) -> *mut c_void;
        pub fn WaitForSingleObject(handle: *mut c_void, milliseconds: u32) -> u32;
        pub fn GetExitCodeProcess(handle: *mut c_void, code: *mut u32) -> i32;
        pub fn TerminateProcess(handle: *mut c_void, code: u32) -> i32;
        pub fn CloseHandle(handle: *mut c_void) -> i32;
    }

    pub const SYNCHRONIZE: u32 = 0x0010_0000;
    pub const PROCESS_QUERY_LIMITED_INFORMATION: u32 = 0x1000;
    pub const PROCESS_TERMINATE: u32 = 0x0001;
    pub const WAIT_OBJECT_0: u32 = 0;
    pub const STILL_ACTIVE: u32 = 259;
}

#[cfg(windows)]
fn process_alive(pid: u32) -> bool {
    unsafe {
        let handle = win32::OpenProcess(
            win32::SYNCHRONIZE | win32::PROCESS_QUERY_LIMITED_INFORMATION,
            0,
            pid,
        );
        if handle.is_null() {
            return false;
        }
        let mut code = 0u32;
        let alive =
            win32::GetExitCodeProcess(handle, &mut code) != 0 && code == win32::STILL_ACTIVE;
        win32::CloseHandle(handle);
        alive
    }
}

#[cfg(windows)]
fn terminate(pid: u32) {
    unsafe {
        let handle = win32::OpenProcess(win32::PROCESS_TERMINATE, 0, pid);
        if !handle.is_null() {
            win32::TerminateProcess(handle, 1);
            win32::CloseHandle(handle);
        }
    }
}

#[cfg(target_os = "linux")]
mod linux_process {
    pub const PR_SET_CHILD_SUBREAPER: i32 = 36;
    pub const WNOHANG: i32 = 1;

    extern "C" {
        pub fn prctl(option: i32, ...) -> i32;
        pub fn waitpid(pid: i32, status: *mut i32, options: i32) -> i32;
    }

    /// Makes orphaned descendants (the app restarted by the first process)
    /// reparent to this test process so their exit status can be reaped.
    pub fn enable_subreaper() {
        unsafe {
            prctl(PR_SET_CHILD_SUBREAPER, 1i32, 0i32, 0i32, 0i32);
        }
    }
}

#[cfg(target_os = "linux")]
fn wait_for_process(pid: u32, timeout: Duration) -> ProcessExit {
    let deadline = Instant::now() + timeout;
    loop {
        let mut status = 0;
        let waited =
            unsafe { linux_process::waitpid(pid as i32, &mut status, linux_process::WNOHANG) };
        if waited == pid as i32 {
            let code = if status & 0x7f == 0 {
                Some((status >> 8) & 0xff)
            } else {
                None
            };
            return ProcessExit::Code(code);
        }
        if waited < 0 {
            let errno = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            if errno == 3 && !process_alive(pid) {
                return ProcessExit::TerminatedUnknown;
            }
        }
        if Instant::now() >= deadline {
            return ProcessExit::TimedOut;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

#[cfg(windows)]
fn wait_for_process(pid: u32, timeout: Duration) -> ProcessExit {
    unsafe {
        let handle = win32::OpenProcess(
            win32::SYNCHRONIZE | win32::PROCESS_QUERY_LIMITED_INFORMATION,
            0,
            pid,
        );
        if handle.is_null() {
            return ProcessExit::TerminatedUnknown;
        }
        let milliseconds = timeout.as_millis().min(u32::MAX as u128) as u32;
        let wait = win32::WaitForSingleObject(handle, milliseconds);
        let mut code = 0u32;
        let outcome = if wait == win32::WAIT_OBJECT_0 {
            if win32::GetExitCodeProcess(handle, &mut code) != 0 {
                ProcessExit::Code(Some(code as i32))
            } else {
                ProcessExit::TerminatedUnknown
            }
        } else {
            ProcessExit::TimedOut
        };
        win32::CloseHandle(handle);
        outcome
    }
}

#[cfg(all(unix, not(target_os = "linux")))]
fn wait_for_process(pid: u32, timeout: Duration) -> ProcessExit {
    let deadline = Instant::now() + timeout;
    while Instant::now() < deadline {
        if !process_alive(pid) {
            // macOS has no subreaper: an orphaned process's status is lost.
            return ProcessExit::TerminatedUnknown;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    ProcessExit::TimedOut
}

/// Kills whatever is still running if the test fails, so a failed run never
/// leaves app processes behind.
struct Processes {
    child: Option<Child>,
    restarted: Option<u32>,
}

impl Drop for Processes {
    fn drop(&mut self) {
        if let Some(child) = self.child.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
        if let Some(pid) = self.restarted.take() {
            if process_alive(pid) {
                terminate(pid);
            }
            #[cfg(target_os = "linux")]
            {
                // Reap the killed process so it does not linger as a zombie.
                let mut status = 0;
                unsafe { linux_process::waitpid(pid as i32, &mut status, 0) };
            }
        }
    }
}

fn read_pids(directory: &Path) -> Vec<u32> {
    std::fs::read_to_string(directory.join("pids.log"))
        .map(|text| {
            text.lines()
                .filter_map(|line| line.split_whitespace().next())
                .filter_map(|pid| pid.parse().ok())
                .collect()
        })
        .unwrap_or_default()
}

fn wait_for_child(child: &mut Child, timeout: Duration) -> Option<ExitStatus> {
    let deadline = Instant::now() + timeout;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {}
            Err(_) => return None,
        }
        if Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
}

fn diagnostics(directory: &Path, child: &mut Child, restarted: Option<u32>) -> String {
    let read = |name: &str| std::fs::read_to_string(directory.join(name)).unwrap_or_default();
    let smoke_log =
        std::fs::read_to_string(directory.join("data").join("smoke.log")).unwrap_or_default();
    format!(
        "first process status: {:?}\nrestarted pid: {restarted:?} alive: {:?}\npids.log:\n{}\nrestore.log:\n{}\nsmoke.log:\n{}",
        child.try_wait(),
        restarted.map(process_alive),
        read("pids.log"),
        read("restore.log"),
        smoke_log
    )
}

fn describe(exit: &ProcessExit) -> String {
    match exit {
        ProcessExit::Code(Some(code)) => format!("exit code {code}"),
        ProcessExit::Code(None) => "terminated by a signal".into(),
        ProcessExit::TerminatedUnknown => "terminated (status not observable)".into(),
        ProcessExit::TimedOut => "did not exit in time".into(),
    }
}

/// Launches the real Tauri application twice: the first launch seeds data,
/// backs it up, changes it, restores the backup and restarts itself; the
/// second launch (same binary, started by the app) checks the restored data,
/// IPC and OCR, writes the result and exits on its own. The test follows
/// both processes instead of killing the app as soon as the result appears.
#[test]
fn real_app_restore_and_restart() {
    if !gui_available() {
        skip("no DISPLAY for the Tauri app on this runner");
        return;
    }
    let _server = match start_static_server() {
        // A release build loads the bundled renderer directly.
        None if !cfg!(debug_assertions) => Vec::new(),
        Some(server) => server,
        None => {
            skip("cannot serve the renderer on port 3000");
            return;
        }
    };
    #[cfg(target_os = "linux")]
    linux_process::enable_subreaper();

    let directory =
        std::env::temp_dir().join(format!("examify-native-restart-{}", uuid::Uuid::new_v4()));
    std::fs::create_dir_all(&directory).unwrap();

    let mut command = std::process::Command::new(env!("CARGO_BIN_EXE_examify"));
    command
        .env("QUIZ_SMOKE", "1")
        .env("QUIZ_SMOKE_RESTORE_TEST", "1")
        .env("QUIZ_SMOKE_RESTORE_DIR", &directory)
        .env("QUIZ_SMOKE_MS", "3000")
        .env("QUIZ_SMOKE_HOLD_MS", "15000")
        .env("QUIZ_OCR_IDLE_MS", "2000")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    #[cfg(windows)]
    command.env("WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS", "--disable-gpu");
    #[cfg(target_os = "linux")]
    {
        command
            .env("WEBKIT_DISABLE_COMPOSITING_MODE", "1")
            .env("LIBGL_ALWAYS_SOFTWARE", "1");
    }

    let child = command
        .spawn()
        .expect("failed to launch the Examify binary");
    let first_pid = Some(child.id());
    let mut processes = Processes {
        child: Some(child),
        restarted: None,
    };

    let result_path = directory.join("result.txt");
    let deadline = Instant::now() + Duration::from_secs(240);
    let mut result = None;
    while Instant::now() < deadline {
        if processes.restarted.is_none() {
            processes.restarted = read_pids(&directory)
                .into_iter()
                .find(|pid| Some(*pid) != first_pid);
        }
        if let Ok(text) = std::fs::read_to_string(&result_path) {
            if !text.trim().is_empty() {
                result = Some(text);
                break;
            }
        }
        std::thread::sleep(Duration::from_millis(250));
    }

    let Some(result) = result else {
        let details = diagnostics(
            &directory,
            processes.child.as_mut().unwrap(),
            processes.restarted,
        );
        panic!("native restore/restart test timed out\n{details}");
    };

    // Both launches must end on their own; nothing is killed on success.
    let first_exit = wait_for_child(processes.child.as_mut().unwrap(), Duration::from_secs(120));
    if first_exit.is_some() {
        processes.child = None;
    }
    let second_exit = processes
        .restarted
        .map(|pid| wait_for_process(pid, Duration::from_secs(120)));
    let second_ok = matches!(
        second_exit,
        Some(ProcessExit::Code(Some(0))) | Some(ProcessExit::TerminatedUnknown)
    );
    if second_ok {
        processes.restarted = None;
    }
    let first_ok = first_exit.map(|status| status.success()).unwrap_or(false);
    let summary = format!(
        "result: {result:?}\nfirst process: {}\nrestarted process: {}",
        first_exit
            .map(|status| format!("{status}"))
            .unwrap_or_else(|| "still running".into()),
        second_exit
            .as_ref()
            .map(describe)
            .unwrap_or_else(|| "never observed".into())
    );

    // Keep the result only if both launches behaved; a PASS written by the
    // second launch is not enough on its own.
    eprintln!("native restart: {summary}");
    assert!(result.starts_with("PASS"), "{summary}");
    assert!(first_ok, "first process did not exit cleanly\n{summary}");
    assert!(
        second_ok,
        "restarted process did not exit cleanly\n{summary}"
    );

    // The restarted app is gone by now, so its files can be released.
    for _ in 0..40 {
        if std::fs::remove_dir_all(&directory).is_ok() {
            break;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}
