fn main() {
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    if let Ok(output) = std::process::Command::new(rustc).arg("--version").output() {
        let version = String::from_utf8_lossy(&output.stdout).trim().to_string();
        println!("cargo:rustc-env=BUILD_RUSTC_VERSION={version}");
    }

    tauri_build::build()
}
