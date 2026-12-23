#!/usr/bin/env node
/*
 * Downloads the official Microsoft ONNX Runtime shared library for a target,
 * verifies the archive and library against resources/onnxruntime/manifest.json,
 * and stores it at resources/onnxruntime/<target>/<library name>.
 *
 * Usage: node scripts/fetch-onnxruntime.mjs [--target <rust target triple>]
 */
import { createHash } from 'node:crypto'
import { execFileSync } from 'node:child_process'
import fs from 'node:fs'
import os from 'node:os'
import path from 'node:path'
import { Readable } from 'node:stream'
import { pipeline } from 'node:stream/promises'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const runtimeDir = path.join(root, 'resources', 'onnxruntime')
const manifestPath = path.join(runtimeDir, 'manifest.json')

function fail(message) {
  console.error(`::error::${message}`)
  process.exit(1)
}

function hostTarget() {
  const key = `${process.platform}-${process.arch}`
  switch (key) {
    case 'win32-x64':
      return 'x86_64-pc-windows-msvc'
    case 'darwin-x64':
      return 'x86_64-apple-darwin'
    case 'darwin-arm64':
      return 'aarch64-apple-darwin'
    case 'linux-x64':
      return 'x86_64-unknown-linux-gnu'
    default:
      fail(`unsupported host ${key}; pass --target explicitly`)
  }
}

function parseArgs(argv) {
  const args = {}
  for (let index = 0; index < argv.length; index += 2) {
    const key = argv[index]
    if (!key.startsWith('--')) throw new Error(`unexpected argument: ${key}`)
    args[key.slice(2)] = argv[index + 1]
  }
  return args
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

function matches(file, spec) {
  if (!fs.existsSync(file)) return false
  return fs.statSync(file).size === spec.sizeBytes && sha256(file) === spec.sha256
}

async function download(url, target) {
  let lastError
  for (let attempt = 1; attempt <= 3; attempt += 1) {
    try {
      const response = await fetch(url)
      if (!response.ok || !response.body) throw new Error(`HTTP ${response.status}`)
      const temporary = `${target}.download`
      await pipeline(Readable.fromWeb(response.body), fs.createWriteStream(temporary))
      fs.renameSync(temporary, target)
      return
    } catch (error) {
      lastError = error
      console.warn(`[ort] download attempt ${attempt} failed for ${url}: ${error.message}`)
      await new Promise((resolve) => setTimeout(resolve, 2000 * attempt))
    }
  }
  throw lastError
}

const args = parseArgs(process.argv.slice(2))
const target = args.target ?? hostTarget()
const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'))
const entry = manifest.targets.find((item) => item.target === target)
if (!entry) fail(`${target} is not listed in ${manifestPath}`)

const destinationDir = path.join(runtimeDir, target)
const destination = path.join(destinationDir, entry.library.name)
fs.mkdirSync(destinationDir, { recursive: true })

if (matches(destination, entry.library)) {
  console.log(`[ort] ${target}/${entry.library.name}: already verified (${entry.library.sha256})`)
  process.exit(0)
}

const work = fs.mkdtempSync(path.join(os.tmpdir(), 'quiz-ort-'))
try {
  const archive = path.join(work, path.basename(new URL(entry.archive.url).pathname))
  console.log(`[ort] downloading ${entry.archive.url}`)
  await download(entry.archive.url, archive)
  const archiveSize = fs.statSync(archive).size
  if (archiveSize !== entry.archive.sizeBytes) {
    fail(`archive size ${archiveSize} does not match manifest ${entry.archive.sizeBytes}`)
  }
  const archiveDigest = sha256(archive)
  if (archiveDigest !== entry.archive.sha256) {
    fail(`archive SHA-256 ${archiveDigest} does not match manifest ${entry.archive.sha256}`)
  }
  console.log(`[ort] archive verified: ${archiveDigest}`)

  execFileSync('tar', ['-xf', archive, '-C', work, entry.library.member], {
    stdio: 'inherit',
  })
  const extracted = path.join(work, ...entry.library.member.split('/'))
  if (!matches(extracted, entry.library)) {
    fail(`${entry.library.member}: size or SHA-256 does not match the manifest`)
  }
  fs.copyFileSync(extracted, destination)
  if (!matches(destination, entry.library)) {
    fail(`${destination}: copied library does not match the manifest`)
  }
  console.log(`[ort] ${target}/${entry.library.name}: verified ${entry.library.sha256}`)
} finally {
  fs.rmSync(work, { recursive: true, force: true })
}
