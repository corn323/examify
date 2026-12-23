#!/usr/bin/env node
/*
 * Checks the set of installers that will be attached to a release: exact
 * count, expected architectures in the file names, and plausible file types.
 *
 * Usage: node scripts/verify-release-assets.mjs --dir artifacts --version 4.0.0
 */
import fs from 'node:fs'
import path from 'node:path'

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

const args = parseArgs(process.argv.slice(2))
if (!args.dir || !args.version) fail('usage: --dir <artifacts> --version <x.y.z>')
const directory = path.resolve(args.dir)
if (!fs.existsSync(directory)) fail(`artifact directory not found: ${directory}`)

const files = fs
  .readdirSync(directory, { withFileTypes: true })
  .filter((entry) => entry.isFile())
  .map((entry) => entry.name)

const exe = files.filter((name) => name.endsWith('.exe'))
const dmg = files.filter((name) => name.endsWith('.dmg'))
const appimage = files.filter((name) => name.endsWith('.AppImage'))
const unexpected = files.filter(
  (name) => !name.endsWith('.exe') && !name.endsWith('.dmg') && !name.endsWith('.AppImage'),
)

if (unexpected.length > 0) fail(`unexpected release files: ${unexpected.join(', ')}`)
if (exe.length !== 1) fail(`expected 1 Windows installer, found ${exe.length}: ${exe.join(', ')}`)
if (dmg.length !== 2) fail(`expected 2 macOS DMGs, found ${dmg.length}: ${dmg.join(', ')}`)
if (appimage.length !== 1) fail(`expected 1 Linux AppImage, found ${appimage.length}: ${appimage.join(', ')}`)
if (files.length !== 4) fail(`expected 4 release artifacts, found ${files.length}`)

for (const name of files) {
  if (!name.includes(args.version)) fail(`${name} does not contain version ${args.version}`)
}
if (!/x64|amd64/i.test(exe[0])) fail(`Windows installer is not x64: ${exe[0]}`)
if (!dmg.some((name) => /x64/i.test(name))) fail('missing macOS x64 DMG')
if (!dmg.some((name) => /aarch64|arm64/i.test(name))) fail('missing macOS arm64 DMG')
if (!/amd64|x64/i.test(appimage[0])) fail(`Linux AppImage is not x64: ${appimage[0]}`)

function head(file, length) {
  const descriptor = fs.openSync(file, 'r')
  try {
    const buffer = Buffer.alloc(length)
    fs.readSync(descriptor, buffer, 0, length, 0)
    return buffer
  } finally {
    fs.closeSync(descriptor)
  }
}

function tail(file, length) {
  const descriptor = fs.openSync(file, 'r')
  try {
    const size = fs.fstatSync(descriptor).size
    const buffer = Buffer.alloc(Math.min(length, size))
    fs.readSync(descriptor, buffer, 0, buffer.length, size - buffer.length)
    return buffer
  } finally {
    fs.closeSync(descriptor)
  }
}

for (const name of files) {
  const file = path.join(directory, name)
  const size = fs.statSync(file).size
  if (size < 20 * 1024 * 1024) fail(`${name} looks too small (${size} bytes)`)
  if (name.endsWith('.exe') && head(file, 2).toString('latin1') !== 'MZ') {
    fail(`${name} is not a PE executable`)
  }
  if (name.endsWith('.AppImage') && head(file, 4).toString('hex') !== '7f454c46') {
    fail(`${name} is not an ELF binary`)
  }
  if (name.endsWith('.dmg')) {
    // hdiutil no longer always ends the file with the magic, so accept it
    // anywhere in the trailing UDIF trailer region.
    if (!tail(file, 1024).includes(Buffer.from('koly'))) fail(`${name} is not a UDIF DMG`)
  }
  console.log(`[release] ${name}: ${(size / (1024 * 1024)).toFixed(2)} MiB`)
}

console.log('[release] artifact set verified')
