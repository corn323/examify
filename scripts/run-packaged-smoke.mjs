#!/usr/bin/env node
/*
 * Installs/extracts a packaged app and runs its OCR smoke test, then checks
 * the report. This is meant for CI runners with a desktop session (Windows,
 * macOS) or xvfb (Linux).
 *
 * Usage: node scripts/run-packaged-smoke.mjs --bundle <installer> --platform <windows|macos|linux>
 */
import { execFileSync, spawnSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const checkScript = path.join(root, 'scripts', 'check-smoke-log.mjs')

function parseArgs(argv) {
  const args = {}
  for (let index = 0; index < argv.length; index += 2) {
    args[argv[index].slice(2)] = argv[index + 1]
  }
  return args
}

function fail(message) {
  console.error(`::error::${message}`)
  process.exit(1)
}

function walk(directory, predicate, found = []) {
  if (!fs.existsSync(directory)) return found
  for (const entry of fs.readdirSync(directory, { withFileTypes: true })) {
    const full = path.join(directory, entry.name)
    if (entry.isDirectory()) walk(full, predicate, found)
    else if (predicate(full)) found.push(full)
  }
  return found
}

const args = parseArgs(process.argv.slice(2))
if (!args.bundle || !args.platform) fail('usage: --bundle <installer> --platform <windows|macos|linux>')
const bundle = path.resolve(args.bundle)
if (!fs.existsSync(bundle)) fail(`installer not found: ${bundle}`)

const work = fs.mkdtempSync(path.join(os.tmpdir(), 'quiz-smoke-'))
const smokeLog = path.join(os.tmpdir(), 'examify-smoke', 'smoke.log')
fs.rmSync(path.dirname(smokeLog), { recursive: true, force: true })

function printCrashReport() {
  if (process.platform !== 'darwin') return
  try {
    const directory = path.join(os.homedir(), 'Library', 'Logs', 'DiagnosticReports')
    const reports = fs
      .readdirSync(directory)
      .filter((name) => /^examify/i.test(name) && name.endsWith('.ips'))
      .map((name) => ({ name, time: fs.statSync(path.join(directory, name)).mtimeMs }))
      .sort((a, b) => b.time - a.time)
    if (reports.length === 0) {
      console.error('[smoke] no macOS crash report found')
      return
    }
    const file = path.join(directory, reports[0].name)
    console.error(`[smoke] newest macOS crash report: ${file}`)
    console.error(fs.readFileSync(file, 'utf8').split(/\r?\n/).slice(0, 220).join('\n'))
  } catch (error) {
    console.error(`[smoke] could not read the macOS crash report: ${error}`)
  }
}

function printSmokeLogTail() {
  try {
    const lines = fs.readFileSync(smokeLog, 'utf8').trimEnd().split(/\r?\n/)
    console.error(`[smoke] last lines of ${smokeLog}:`)
    console.error(lines.slice(-40).join('\n'))
  } catch {
    console.error(`[smoke] no smoke log was written at ${smokeLog}`)
  }
}

const env = {
  ...process.env,
  QUIZ_SMOKE: '1',
  QUIZ_SMOKE_MS: process.env.QUIZ_SMOKE_MS ?? '5000',
  QUIZ_OCR_IDLE_MS: process.env.QUIZ_OCR_IDLE_MS ?? '5000',
  QUIZ_OCR_TRACE: process.env.QUIZ_OCR_TRACE ?? '1',
  WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS:
    process.env.WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS ?? '--disable-gpu',
}
if (args.platform === 'linux') {
  env.WEBKIT_DISABLE_COMPOSITING_MODE = process.env.WEBKIT_DISABLE_COMPOSITING_MODE ?? '1'
  env.LIBGL_ALWAYS_SOFTWARE = process.env.LIBGL_ALWAYS_SOFTWARE ?? '1'
}

const timeout = Number(process.env.QUIZ_SMOKE_TIMEOUT_MS ?? 240000)
let cleanup = () => {}
let target

try {
  if (args.platform === 'windows') {
    const installDir = path.join(work, 'install')
    console.log(`[smoke] installing ${path.basename(bundle)} to ${installDir}`)
    const install = spawnSync(bundle, ['/S', `/D=${installDir}`], { stdio: 'inherit', timeout })
    if (install.status !== 0) fail(`installer exited with ${install.status}`)
    const executables = walk(installDir, (file) => /^examify\.exe$/i.test(path.basename(file)))
    if (executables.length === 0) fail('installed examify.exe not found')
    target = executables[0]
    cleanup = () => {
      const uninstallers = walk(installDir, (file) => /^uninstall.*\.exe$/i.test(path.basename(file)))
      for (const uninstaller of uninstallers) {
        spawnSync(uninstaller, ['/S'], { stdio: 'ignore', timeout: 60000 })
      }
    }
  } else if (args.platform === 'linux') {
    fs.chmodSync(bundle, 0o755)
    execFileSync(bundle, ['--appimage-extract'], { cwd: work, stdio: 'inherit' })
    target = path.join(work, 'squashfs-root', 'AppRun')
    if (!fs.existsSync(target)) fail('AppImage AppRun not found')
  } else if (args.platform === 'macos') {
    const mount = path.join(work, 'mnt')
    fs.mkdirSync(mount)
    execFileSync('hdiutil', ['attach', '-nobrowse', '-readonly', '-mountpoint', mount, bundle], {
      stdio: 'inherit',
    })
    cleanup = () => {
      try {
        execFileSync('hdiutil', ['detach', mount], { stdio: 'ignore' })
      } catch {
        // best effort
      }
    }
    const apps = walk(mount, (file) => /^examify$/i.test(path.basename(file)) && file.includes(`${path.sep}Contents${path.sep}MacOS${path.sep}`))
    if (apps.length === 0) fail('app executable not found in DMG')
    target = apps[0]
    // Run the bundle from a writable copy so quarantine flags and code
    // signature validation behave like an installed app, not a read-only DMG.
    const bundleRoot = target.slice(0, target.indexOf(`${path.sep}Contents${path.sep}`))
    const installed = path.join(work, 'Examify Studio.app')
    fs.cpSync(bundleRoot, installed, { recursive: true })
    target = path.join(installed, 'Contents', 'MacOS', path.basename(target))
    try {
      execFileSync('xattr', ['-dr', 'com.apple.quarantine', installed], { stdio: 'ignore' })
    } catch {
      // No quarantine attribute is the normal case for locally built apps.
    }
  } else {
    fail(`unsupported platform: ${args.platform}`)
  }

  console.log(`[smoke] launching ${target}`)
  // Maximizing a window needs a window manager: Xvfb alone has none, so the
  // window-control assertions would fail for reasons unrelated to the app.
  const command =
    args.platform === 'linux' && !process.env.DISPLAY
      ? {
          file: 'xvfb-run',
          args: [
            '-a',
            '--server-args=-screen 0 1440x900x24',
            'sh',
            '-c',
            'openbox >/dev/null 2>&1 & sleep 1; exec "$0"',
            target,
          ],
        }
      : { file: target, args: [] }
  const started = Date.now()
  const run = spawnSync(command.file, command.args, { env, stdio: 'inherit', timeout })
  const elapsed = Date.now() - started
  const timedOut = run.error?.code === 'ETIMEDOUT' || (elapsed >= timeout - 1000 && run.signal != null)
  if (timedOut) {
    printSmokeLogTail()
    fail(`smoke test timed out after ${elapsed}ms (signal ${run.signal ?? 'none'})`)
  }
  if (run.error) {
    printSmokeLogTail()
    fail(`smoke app could not be launched: ${run.error.message}`)
  }
  if (run.signal) {
    printSmokeLogTail()
    printCrashReport()
    fail(`smoke app was terminated by signal ${run.signal} after ${elapsed}ms (status ${run.status ?? 'null'})`)
  }
  if (run.status !== 0) {
    printSmokeLogTail()
    fail(`smoke app exited with code ${run.status} after ${elapsed}ms`)
  }

  if (!fs.existsSync(smokeLog)) fail(`smoke log missing: ${smokeLog}`)
  const expectedPlatform = { windows: 'win32', macos: 'darwin', linux: 'linux' }[args.platform]
  const check = spawnSync(process.execPath, [checkScript, smokeLog, expectedPlatform], {
    stdio: 'inherit',
    timeout: 60000,
  })
  if (check.status !== 0) fail('smoke report checks failed')
  console.log('[smoke] packaged app startup and OCR smoke test passed')
} finally {
  try {
    cleanup()
  } catch {
    // best effort
  }
  fs.rmSync(work, { recursive: true, force: true })
}
