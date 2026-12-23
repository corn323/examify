#!/usr/bin/env node
/*
 * Build the Windows MSIX package layout and pack it with the Microsoft
 * WinApp CLI, following the official Tauri guide:
 *   https://learn.microsoft.com/en-us/windows/apps/dev-tools/winapp-cli/guides/tauri
 *
 * Adapted from the fan-interactify pipeline (same publisher, already
 * listed on the Store). Two manifests, deliberately distinct identities
 * (see docs/msix-store.md):
 *   msix/Package.appxmanifest      FORMAL Microsoft Store identity
 *     (Identity Name corn323.ExamifyStudio, Publisher
 *     CN=28872353-F7BD-4081-9A07-F78441E64297, PublisherDisplayName
 *     corn323, from Partner Center Product identity; store name
 *     "Examify Studio" because "Examify" was already taken).
 *     Used ONLY for Store packages. Not yet listed on the Store.
 *   msix/Package.Dev.appxmanifest  TEMPORARY dev identity
 *     (ExamifyStudioDevTemporary). Used ONLY for local/CI sideload
 *     tests. Never submittable.
 *
 * Signing modes (exactly one of):
 *   (default)        dev manifest + development self-signed via
 *                    `winapp cert generate` + `winapp pack --cert`.
 *                    Installable LOCALLY/CI only after the dev
 *                    certificate is trusted. NOT a trusted/Microsoft
 *                    signature.
 *   --no-sign        formal manifest + unsigned (`winapp pack
 *                    --no-sign`), the form the Microsoft Store re-signs
 *                    on submission. Not directly installable.
 *   --store-dev-sign formal manifest + a dev certificate whose subject
 *                    is the formal Publisher. LOCAL install / Windows
 *                    App Certification Kit smoke test only -- never the
 *                    artifact submitted to Partner Center.
 *
 * Architecture: x64 only. resources/onnxruntime/manifest.json has no
 * Windows ARM64 target, so an ARM64 package cannot ship a working OCR
 * runtime today; ARM64 users keep using the NSIS build. The exe's PE
 * machine type is verified before packing.
 *
 * The staged layout mirrors the NSIS install directory (Tauri resources
 * are external files next to the exe, resolved via resource_dir() in
 * src-tauri/src/lib.rs):
 *   examify.exe                    main executable
 *   ocr/                           OCR models + manifest
 *                                  (resources/ocr, fetched beforehand)
 *   onnxruntime/<target>/          onnxruntime.dll + manifest.json
 *                                  (resources/onnxruntime, fetched)
 *   Assets/                        Store/tile logos (src-tauri/icons)
 *   Package.appxmanifest
 *   LICENSE.txt / THIRD-PARTY-NOTICES.txt
 *
 * The MSVC runtime that onnxruntime.dll needs is NOT staged: MSIX
 * cannot run vc_redist, so the manifest declares the
 * Microsoft.VCLibs.140.00.UWPDesktop framework dependency and the
 * Store delivers it at install time (see docs/msix-store.md).
 *
 * Prerequisites: Windows, Node 24, pnpm, Rust stable, fetched OCR
 * models + ONNX Runtime + VC++ redistributable (pnpm models:fetch /
 * pnpm ort:fetch / pnpm vcredist:fetch; the last is only needed for
 * the Tauri build's resource check, it is not staged), and the
 * WinApp CLI (`winget install Microsoft.WinAppCli --source winget`).
 *
 * Usage:
 *   node scripts/pack-msix.mjs [--skip-build] [--no-sign | --store-dev-sign]
 */
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'
import process from 'node:process'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const msixDir = path.join(root, 'msix')
const formalManifestPath = path.join(msixDir, 'Package.appxmanifest')
const devManifestPath = path.join(msixDir, 'Package.Dev.appxmanifest')
const exeName = 'examify.exe'
const rustTarget = 'x86_64-pc-windows-msvc'

// --- Argument parsing -------------------------------------------------------
const rawArgs = process.argv.slice(2)
const flags = new Set()
for (const a of rawArgs) {
  if (!a.startsWith('--')) {
    console.error(`[pack-msix] unexpected argument: ${a}`)
    process.exit(1)
  }
  flags.add(a)
}
for (const f of flags) {
  if (!['--skip-build', '--no-sign', '--store-dev-sign'].includes(f)) {
    console.error(`[pack-msix] unknown flag: ${f} (x64 only; no --arch/--bundle)`)
    process.exit(1)
  }
}
const skipBuild = flags.has('--skip-build')
const noSign = flags.has('--no-sign')
const storeDevSign = flags.has('--store-dev-sign')
if (noSign && storeDevSign) {
  console.error('[pack-msix] pick at most one of --no-sign / --store-dev-sign')
  process.exit(1)
}
const isFormal = noSign || storeDevSign
const sourceManifestPath = isFormal ? formalManifestPath : devManifestPath

// Formal identity expected from Partner Center (maintainer-confirmed
// 2026-12-24). Enforced whenever the formal manifest is used so an
// accidental edit cannot silently produce a wrong-identity submission.
const FORMAL_IDENTITY = {
  name: 'corn323.ExamifyStudio',
  publisher: 'CN=28872353-F7BD-4081-9A07-F78441E64297',
  publisherDisplayName: 'corn323',
}

function run(cmd, cmdArgs, opts = {}) {
  const result = spawnSync(cmd, cmdArgs, {
    stdio: 'inherit',
    shell: process.platform === 'win32',
    ...opts,
    env: { WINAPP_CLI_TELEMETRY_OPTOUT: '1', ...process.env, ...(opts.env ?? {}) },
  })
  if (result.error) throw result.error
  if (result.status !== 0) {
    console.error(`[pack-msix] FAILED: ${cmd} ${cmdArgs.join(' ')} (exit ${result.status})`)
    process.exit(result.status ?? 1)
  }
  return result
}

function runCapture(cmd, cmdArgs, opts = {}) {
  const result = spawnSync(cmd, cmdArgs, {
    encoding: 'utf8',
    shell: process.platform === 'win32',
    ...opts,
    env: { WINAPP_CLI_TELEMETRY_OPTOUT: '1', ...process.env, ...(opts.env ?? {}) },
  })
  if (result.error) throw result.error
  if (result.status !== 0) {
    console.error(`[pack-msix] FAILED: ${cmd} ${cmdArgs.join(' ')} (exit ${result.status})`)
    console.error(result.stdout ?? '')
    console.error(result.stderr ?? '')
    process.exit(result.status ?? 1)
  }
  return result.stdout ?? ''
}

function copyDir(src, dst) {
  fs.mkdirSync(dst, { recursive: true })
  for (const entry of fs.readdirSync(src, { withFileTypes: true })) {
    const s = path.join(src, entry.name)
    const d = path.join(dst, entry.name)
    if (entry.isDirectory()) copyDir(s, d)
    else if (entry.isFile()) fs.copyFileSync(s, d)
  }
}

function sha256(file) {
  return createHash('sha256').update(fs.readFileSync(file)).digest('hex')
}

// PE machine type from the exe header: 0x8664 = x64.
function peMachine(file) {
  const buf = fs.readFileSync(file)
  if (buf.length < 0x40 || buf.toString('ascii', 0, 2) !== 'MZ') return null
  const peOffset = buf.readUInt32LE(0x3c)
  if (buf.length < peOffset + 6 || buf.toString('ascii', peOffset, peOffset + 4) !== 'PE\0\0') return null
  return buf.readUInt16LE(peOffset + 4)
}

function exePath() {
  const candidates = [
    path.join(root, 'src-tauri', 'target', rustTarget, 'release', exeName),
    path.join(root, 'src-tauri', 'target', 'release', exeName),
  ]
  return candidates.find((p) => fs.existsSync(p)) ?? candidates[0]
}

// --- Manifest checks: four-part version sync + identity per mode ----------
if (!fs.existsSync(sourceManifestPath)) {
  console.error(`[pack-msix] manifest missing: ${sourceManifestPath}`)
  process.exit(1)
}
const manifestRaw = fs.readFileSync(sourceManifestPath, 'utf8')
const identityMatch = manifestRaw.match(/<Identity\b[^>]*>/s)?.[0] ?? ''
const attr = (name) => identityMatch.match(new RegExp(`${name}="([^"]+)"`))?.[1]
const identityName = attr('Name')
const publisher = attr('Publisher')
const manifestVersion = attr('Version')
const processorArchitecture = attr('ProcessorArchitecture')
const publisherDisplayName = manifestRaw.match(/<PublisherDisplayName>([^<]+)<\/PublisherDisplayName>/)?.[1]
const tauriConf = JSON.parse(fs.readFileSync(path.join(root, 'src-tauri', 'tauri.conf.json'), 'utf8'))
const expectedVersion = `${tauriConf.version}.0`
if (!identityName || !publisher || !manifestVersion || !publisherDisplayName) {
  console.error('[pack-msix] Identity Name/Publisher/Version and PublisherDisplayName must all be set in the manifest')
  process.exit(1)
}
if (manifestVersion !== expectedVersion) {
  console.error(`[pack-msix] MSIX version ${manifestVersion} != tauri version four-part ${expectedVersion}. Update the manifest Version.`)
  process.exit(1)
}
if (processorArchitecture !== 'x64') {
  console.error(`[pack-msix] ProcessorArchitecture must be x64 (got ${processorArchitecture}); Windows ARM64 has no ONNX Runtime target yet.`)
  process.exit(1)
}
if (isFormal) {
  const mismatches = []
  if (identityName !== FORMAL_IDENTITY.name) mismatches.push(`Identity Name=${identityName}`)
  if (publisher !== FORMAL_IDENTITY.publisher) mismatches.push(`Publisher=${publisher}`)
  if (publisherDisplayName !== FORMAL_IDENTITY.publisherDisplayName) mismatches.push(`PublisherDisplayName=${publisherDisplayName}`)
  if (mismatches.length > 0) {
    console.error(`[pack-msix] FORMAL manifest identity mismatch (${mismatches.join(', ')}).`)
    console.error(`[pack-msix] Expected Name=${FORMAL_IDENTITY.name} Publisher=${FORMAL_IDENTITY.publisher} PublisherDisplayName=${FORMAL_IDENTITY.publisherDisplayName}.`)
    console.error('[pack-msix] Refusing to pack a wrong-identity Store package; fix msix/Package.appxmanifest.')
    process.exit(1)
  }
} else if (!/temporary/i.test(identityName) || !/temporary/i.test(publisher)) {
  console.error('[pack-msix] dev manifest lost its temporary identity markers; refusing to mix dev and formal identities.')
  process.exit(1)
}
console.log(`[pack-msix] mode=${isFormal ? (storeDevSign ? 'formal+devcert(local only)' : 'formal unsigned (Store)') : 'dev self-signed'} manifest=${path.basename(sourceManifestPath)} identity=${identityName} publisher=${publisher} version=${manifestVersion}`)
if (!isFormal) {
  console.warn('[pack-msix] WARNING: TEMPORARY development identity (not the Partner Center identity).')
  console.warn('[pack-msix] Local/CI sideload verification ONLY; never upload to the Store.')
}
if (storeDevSign) {
  console.warn('[pack-msix] WARNING: formal identity signed with a LOCAL dev certificate (install/WACK smoke test only).')
  console.warn('[pack-msix] Submit the --no-sign package to Partner Center, never this file.')
}

// --- WinApp CLI presence (official distribution: winget Microsoft.WinAppCli)
try {
  runCapture('winapp', ['--version'])
} catch {
  console.error('[pack-msix] `winapp` CLI not found. Install with:')
  console.error('  winget install Microsoft.WinAppCli --source winget')
  process.exit(1)
}
console.log('[pack-msix] winapp CLI found')

// --- Fetched resources must exist (models/runtime are not in git) ----------
const requiredResources = [
  ['resources/ocr/models/manifest.json', 'pnpm models:fetch'],
  ['resources/ocr/models/rapid-latex-ocr/encoder.onnx', 'pnpm models:fetch'],
  ['resources/ocr/models/rapid-latex-ocr/decoder.onnx', 'pnpm models:fetch'],
  ['resources/onnxruntime/manifest.json', 'pnpm ort:fetch'],
  ['resources/onnxruntime/x86_64-pc-windows-msvc/onnxruntime.dll', 'node scripts/fetch-onnxruntime.mjs --target x86_64-pc-windows-msvc'],
]
for (const [rel, hint] of requiredResources) {
  if (!fs.existsSync(path.join(root, rel))) {
    console.error(`[pack-msix] fetched resource missing: ${rel}`)
    console.error(`[pack-msix] Fetch it first: ${hint}`)
    process.exit(1)
  }
}

// --- Build the app (release exe, no NSIS bundle) ----------------------------
if (!skipBuild) {
  run('pnpm', ['tauri', 'build', '--no-bundle', '--target', rustTarget], { cwd: root })
}
const exe = exePath()
if (!fs.existsSync(exe)) {
  console.error(`[pack-msix] release exe missing: ${exe}`)
  console.error(`[pack-msix] Build it first (pnpm tauri build --no-bundle --target ${rustTarget}) or omit --skip-build.`)
  process.exit(1)
}
const machine = peMachine(exe)
if (machine !== 0x8664) {
  console.error(`[pack-msix] PE machine mismatch: got 0x${(machine ?? -1).toString(16)}, expected 0x8664 x64 (${exe})`)
  process.exit(1)
}
console.log(`[pack-msix] exe verified: PE machine 0x8664 ${exe}`)

// --- Staging layout (mirrors the NSIS install directory) --------------------
const stagingDir = path.join(root, 'msix-staging-x64')
fs.rmSync(stagingDir, { recursive: true, force: true })
fs.mkdirSync(path.join(stagingDir, 'Assets'), { recursive: true })
fs.copyFileSync(exe, path.join(stagingDir, exeName))
copyDir(path.join(root, 'resources', 'ocr'), path.join(stagingDir, 'ocr'))
copyDir(path.join(root, 'resources', 'onnxruntime'), path.join(stagingDir, 'onnxruntime'))
for (const logo of ['StoreLogo.png', 'Square150x150Logo.png', 'Square44x44Logo.png', 'Square310x310Logo.png']) {
  const src = path.join(root, 'src-tauri', 'icons', logo)
  if (!fs.existsSync(src)) {
    console.error(`[pack-msix] icon missing: ${src}`)
    process.exit(1)
  }
  fs.copyFileSync(src, path.join(stagingDir, 'Assets', logo))
}
fs.writeFileSync(path.join(stagingDir, 'Package.appxmanifest'), manifestRaw)
fs.copyFileSync(path.join(root, 'LICENSE'), path.join(stagingDir, 'LICENSE.txt'))
fs.copyFileSync(path.join(msixDir, 'THIRD-PARTY-NOTICES.txt'), path.join(stagingDir, 'THIRD-PARTY-NOTICES.txt'))

const REQUIRED_ENTRIES = [
  exeName,
  'Package.appxmanifest',
  'LICENSE.txt',
  'THIRD-PARTY-NOTICES.txt',
  'Assets/StoreLogo.png',
  'Assets/Square150x150Logo.png',
  'Assets/Square44x44Logo.png',
  'ocr/models/manifest.json',
  'ocr/models/rapid-latex-ocr/encoder.onnx',
  'ocr/models/rapid-latex-ocr/decoder.onnx',
  'onnxruntime/manifest.json',
  'onnxruntime/x86_64-pc-windows-msvc/onnxruntime.dll',
]
for (const rel of REQUIRED_ENTRIES) {
  if (!fs.existsSync(path.join(stagingDir, rel))) {
    console.error(`[pack-msix] staged file missing: ${rel}`)
    process.exit(1)
  }
}
console.log(`[pack-msix] staging layout ready: ${stagingDir}`)

function listPackageEntries(pkgPath) {
  // MSIX is a ZIP; `tar` ships with Windows 10+.
  try {
    return runCapture('tar', ['-tf', pkgPath])
  } catch {
    console.warn('[pack-msix] `tar` unavailable; falling back to PowerShell ZipFile listing')
    return runCapture('powershell', ['-NoProfile', '-Command',
      `Add-Type -AssemblyName System.IO.Compression.FileSystem; [IO.Compression.ZipFile]::OpenRead('${pkgPath.replaceAll("'", "''")}').Entries | ForEach-Object { $_.FullName }`])
  }
}

function verifyPackageEntries(pkgPath) {
  const entries = listPackageEntries(pkgPath)
    .split(/\r?\n/)
    .map((s) => s.trim().replaceAll('\\', '/'))
    .filter(Boolean)
  const missing = REQUIRED_ENTRIES.filter((e) => !entries.includes(e))
  if (missing.length > 0) {
    console.error(`[pack-msix] package missing entries: ${missing.join(', ')}`)
    console.error(`[pack-msix] actual entries:\n${entries.join('\n')}`)
    process.exit(1)
  }
  console.log(`[pack-msix] verified package: ${entries.length} entries incl. exe, manifest, Assets, ocr/, onnxruntime/, notices`)
}

// --- Pack ---------------------------------------------------------------------
const suffix = storeDevSign
  ? 'StoreIdentityDevSignedLocalOnly'
  : isFormal
    ? 'UnsignedForStore'
    : 'DevSelfSigned'
const outName = `ExamifyStudio_${manifestVersion}_x64_${suffix}.msix`
const outPath = path.join(msixDir, outName)
fs.rmSync(outPath, { force: true })

const packArgs = [
  'pack', stagingDir,
  '--manifest', path.join(stagingDir, 'Package.appxmanifest'),
  '--exe', exeName,
  '--output', outPath,
]
if (noSign) {
  packArgs.push('--no-sign')
  run('winapp', packArgs)
} else {
  // Dev or formal-local: a dev certificate generated from the SELECTED
  // manifest so its subject matches that manifest's Publisher. The
  // formal-local cert is kept in a separate file from the temporary dev
  // cert so subjects can never be crossed.
  const certPath = path.join(msixDir, isFormal ? 'store-devcert.pfx' : 'devcert.pfx')
  run('winapp', [
    'cert', 'generate',
    '--manifest', sourceManifestPath,
    '--output', certPath,
    '--if-exists', 'skip',
  ])
  run('winapp', [...packArgs, '--cert', certPath])
}

if (!fs.existsSync(outPath)) {
  console.error(`[pack-msix] winapp pack did not produce: ${outPath}`)
  process.exit(1)
}
verifyPackageEntries(outPath)
console.log(`[pack-msix] ${outName} size=${fs.statSync(outPath).size} sha256=${sha256(outPath)}`)
console.log(`[pack-msix] full path: ${outPath}`)
