#!/usr/bin/env node
/*
 * Verifies the contents of a packaged Tauri installer:
 * - the OCR model files are inside the bundle, with the manifest size and SHA-256
 * - an ONNX Runtime shared library is bundled if the build produced one
 * - the application executable exists and the artifact name carries the version
 *
 * Usage: node scripts/verify-bundle.mjs --bundle <installer> --platform <windows|macos|linux> --version <x.y.z>
 *          [--target <rust target triple>] [--max-glibc <x.y>] [--max-macos <x.y>]
 */
import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'

function parseArgs(argv) {
  const args = {}
  for (let index = 0; index < argv.length; index += 2) {
    const key = argv[index]
    if (!key.startsWith('--')) throw new Error(`unexpected argument: ${key}`)
    args[key.slice(2)] = argv[index + 1]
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

function sha256(file) {
  const hash = createHash('sha256')
  const buffer = Buffer.allocUnsafe(1024 * 1024)
  const descriptor = fs.openSync(file, 'r')
  try {
    for (;;) {
      const read = fs.readSync(descriptor, buffer, 0, buffer.length, null)
      if (read === 0) break
      hash.update(buffer.subarray(0, read))
    }
  } finally {
    fs.closeSync(descriptor)
  }
  return hash.digest('hex')
}

function find7z() {
  const candidates = [
    process.env.SEVEN_ZIP,
    '7z',
    'C:\\Program Files\\7-Zip\\7z.exe',
    'C:\\Program Files (x86)\\7-Zip\\7z.exe',
  ].filter(Boolean)
  for (const candidate of candidates) {
    try {
      execFileSync(candidate, ['i'], { stdio: 'ignore' })
      return candidate
    } catch {
      // try the next candidate
    }
  }
  fail('7-Zip is required to inspect the Windows installer')
}

function extract(bundle, platform) {
  const temp = fs.mkdtempSync(path.join(os.tmpdir(), 'quiz-bundle-'))
  if (platform === 'windows') {
    execFileSync(find7z(), ['x', '-y', `-o${temp}`, bundle], { stdio: 'inherit' })
    return { directory: temp, temp }
  }
  if (platform === 'macos') {
    const mount = path.join(temp, 'mnt')
    fs.mkdirSync(mount)
    execFileSync('hdiutil', ['attach', '-nobrowse', '-readonly', '-mountpoint', mount, bundle], {
      stdio: 'inherit',
    })
    return { directory: mount, mount, temp }
  }
  if (platform === 'linux') {
    fs.chmodSync(bundle, 0o755)
    execFileSync(bundle, ['--appimage-extract'], { cwd: temp, stdio: 'inherit' })
    return { directory: path.join(temp, 'squashfs-root'), temp }
  }
  fail(`unsupported platform: ${platform}`)
}

function verifyModels(directory) {
  const encoders = walk(directory, (file) => path.basename(file) === 'encoder.onnx')
  if (encoders.length !== 1) {
    fail(`expected exactly one encoder.onnx in the bundle, found ${encoders.length}`)
  }
  const modelDir = path.dirname(encoders[0])
  const modelsDir = path.dirname(modelDir)
  const manifestPath = path.join(modelsDir, 'manifest.json')
  if (!fs.existsSync(manifestPath)) fail(`missing OCR manifest at ${manifestPath}`)
  const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'))
  if (!Array.isArray(manifest.models) || manifest.models.length === 0) {
    fail('OCR manifest does not list any model')
  }

  let total = 0
  for (const model of manifest.models) {
    for (const file of model.files) {
      const target = path.join(modelsDir, model.id, file.name)
      if (!fs.existsSync(target)) fail(`missing bundled OCR model file: ${target}`)
      const size = fs.statSync(target).size
      if (size !== file.sizeBytes) {
        fail(`${target}: size ${size} does not match manifest ${file.sizeBytes}`)
      }
      const digest = sha256(target)
      if (digest !== file.sha256) {
        fail(`${target}: SHA-256 ${digest} does not match manifest ${file.sha256}`)
      }
      total += size
      console.log(`[bundle] OCR ${model.id}/${file.name}: ${size} bytes, sha256 ok`)
    }
  }
  console.log(`[bundle] OCR model payload verified: ${(total / (1024 * 1024)).toFixed(2)} MiB`)
}

function verifyOrt(directory, target) {
  const manifests = walk(
    directory,
    (file) => path.basename(file) === 'manifest.json' && path.basename(path.dirname(file)) === 'onnxruntime',
  )
  if (manifests.length !== 1) {
    fail(`expected exactly one bundled ONNX Runtime manifest, found ${manifests.length}`)
  }
  const manifest = JSON.parse(fs.readFileSync(manifests[0], 'utf8'))
  const libraries = walk(directory, (file) =>
    /^(onnxruntime\.dll|libonnxruntime\.so|libonnxruntime\.dylib)$/.test(path.basename(file)),
  )
  if (libraries.length !== 1) {
    fail(`expected exactly one bundled ONNX Runtime library, found ${libraries.length}`)
  }
  const library = libraries[0]
  const name = path.basename(library)
  const candidates = manifest.targets.filter(
    (entry) => entry.library.name === name && (!target || entry.target === target),
  )
  if (candidates.length === 0) {
    fail(`no ONNX Runtime manifest entry for ${name}${target ? ` (${target})` : ''}`)
  }
  const size = fs.statSync(library).size
  const digest = sha256(library)
  const matched = candidates.find(
    (entry) => entry.library.sizeBytes === size && entry.library.sha256 === digest,
  )
  if (!matched) {
    fail(
      `bundled ONNX Runtime ${name} does not match the pinned manifest (size ${size}, sha256 ${digest})`,
    )
  }
  console.log(
    `[bundle] ONNX Runtime ${name}: ${size} bytes, sha256 ok (${matched.target}, version ${manifest.version})`,
  )
}

function verifyVcRuntime(directory) {
  const installers = walk(directory, (file) => /^vc_redist\.x64\.exe$/i.test(path.basename(file)))
  if (installers.length !== 1) {
    fail(`expected exactly one bundled VC++ redistributable, found ${installers.length}`)
  }
  const size = fs.statSync(installers[0]).size
  if (size < 10 * 1024 * 1024) fail(`bundled VC++ redistributable looks invalid: ${size} bytes`)
  console.log(`[bundle] VC++ redistributable: ${size} bytes`)
}

function verifyExecutable(directory, platform) {
  const name = 'examify'
  const candidates =
    platform === 'windows'
      ? walk(directory, (file) => new RegExp(`^${name}\\.exe$`, 'i').test(path.basename(file)))
      : platform === 'macos'
        ? walk(
            directory,
            (file) =>
              path.basename(file).toLowerCase() === name &&
              file.split(path.sep).join('/').toLowerCase().includes('/contents/macos/'),
          )
        : walk(directory, (file) => new RegExp(`^${name}$`, 'i').test(path.basename(file)))
  if (candidates.length === 0) fail(`bundled ${name} executable not found`)
  for (const candidate of candidates) {
    const size = fs.statSync(candidate).size
    if (size < 1024 * 1024) fail(`bundled executable looks empty: ${candidate} (${size} bytes)`)
    console.log(`[bundle] executable ${path.relative(directory, candidate)}: ${size} bytes`)
  }
}

function parseVersion(text) {
  return String(text)
    .split('.')
    .map((part) => Number(part) || 0)
}

function formatVersion(parts) {
  return parts.join('.')
}

function compareVersions(a, b) {
  for (let index = 0; index < Math.max(a.length, b.length); index += 1) {
    const difference = (a[index] ?? 0) - (b[index] ?? 0)
    if (difference !== 0) return difference
  }
  return 0
}

function machoMinOs(file) {
  const data = fs.readFileSync(file)
  if (data.length < 32 || data.readUInt32LE(0) !== 0xfeedfacf) return null
  const commands = data.readUInt32LE(16)
  let offset = 32
  let minimum = null
  for (let index = 0; index < commands; index += 1) {
    const command = data.readUInt32LE(offset)
    const size = data.readUInt32LE(offset + 4)
    const decode = (value) => [value >>> 16, (value >>> 8) & 255, value & 255]
    if (command === 0x32) minimum = decode(data.readUInt32LE(offset + 12))
    else if (command === 0x24) minimum = decode(data.readUInt32LE(offset + 8))
    offset += size
  }
  return minimum
}

function maxGlibcVersion(file) {
  const text = fs.readFileSync(file).toString('latin1')
  let maximum = null
  for (const match of text.matchAll(/GLIBC_(\d+)\.(\d+)(?:\.(\d+))?/g)) {
    const version = [Number(match[1]), Number(match[2]), Number(match[3] ?? 0)]
    if (!maximum || compareVersions(version, maximum) > 0) maximum = version
  }
  return maximum
}

function compatibilityTargets(directory, platform) {
  if (platform === 'macos') {
    return walk(
      directory,
      (file) => /^examify$/i.test(path.basename(file)) || path.basename(file) === 'libonnxruntime.dylib',
    )
  }
  if (platform === 'linux') {
    return walk(
      directory,
      (file) => /^examify$/i.test(path.basename(file)) || path.basename(file) === 'libonnxruntime.so',
    )
  }
  return []
}

function verifyNativeCompatibility(directory, platform, args) {
  if (platform !== 'macos' && platform !== 'linux') return
  const files = [
    ...new Set(
      compatibilityTargets(directory, platform).map((file) => {
        try {
          return fs.realpathSync(file)
        } catch {
          return file
        }
      }),
    ),
  ]
  if (files.length === 0) fail(`no executables found to check ${platform} compatibility`)
  const limit =
    platform === 'macos'
      ? args['max-macos']
        ? parseVersion(args['max-macos'])
        : null
      : args['max-glibc']
        ? parseVersion(args['max-glibc'])
        : null
  for (const file of files) {
    const measured = platform === 'macos' ? machoMinOs(file) : maxGlibcVersion(file)
    if (!measured) continue
    const label = platform === 'macos' ? 'minimum macOS' : 'maximum GLIBC'
    console.log(`[compat] ${path.basename(file)}: ${label} ${formatVersion(measured)}`)
    if (limit && compareVersions(measured, limit) > 0) {
      fail(
        `${path.basename(file)} requires ${label} ${formatVersion(measured)}, above the supported ${formatVersion(limit)}`,
      )
    }
  }
}

const args = parseArgs(process.argv.slice(2))
for (const required of ['bundle', 'platform', 'version']) {
  if (!args[required]) fail(`missing --${required}`)
}
const bundle = path.resolve(args.bundle)
if (!fs.existsSync(bundle)) fail(`installer not found: ${bundle}`)
if (!path.basename(bundle).includes(args.version)) {
  fail(`installer name ${path.basename(bundle)} does not contain version ${args.version}`)
}
const size = fs.statSync(bundle).size
if (size < 1024 * 1024) fail(`installer looks empty: ${bundle} (${size} bytes)`)
console.log(`[bundle] ${path.basename(bundle)}: ${(size / (1024 * 1024)).toFixed(2)} MiB`)

const extracted = extract(bundle, args.platform)
try {
  verifyExecutable(extracted.directory, args.platform)
  verifyModels(extracted.directory)
  verifyOrt(extracted.directory, args.target)
  if (args.platform === 'windows') verifyVcRuntime(extracted.directory)
  verifyNativeCompatibility(extracted.directory, args.platform, args)
} finally {
  if (extracted.mount) {
    try {
      execFileSync('hdiutil', ['detach', extracted.mount], { stdio: 'inherit' })
    } catch {
      // best effort
    }
  }
  fs.rmSync(extracted.temp, { recursive: true, force: true })
}

console.log(`[bundle] verification passed for ${path.basename(bundle)}`)
