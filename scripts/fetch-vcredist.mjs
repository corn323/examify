#!/usr/bin/env node
/*
 * Downloads the official Microsoft Visual C++ 2015-2022 x64 Redistributable
 * used by the Windows installer. ONNX Runtime links against the VC++ runtime
 * (MSVCP140 / VCRUNTIME140 / VCRUNTIME140_1), which is not part of a clean
 * Windows install.
 *
 * The installer is fetched from Microsoft's stable link and its Authenticode
 * signature is verified, so no unverified binary is ever shipped.
 *
 * Usage: node scripts/fetch-vcredist.mjs [--force]
 */
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import fs from 'node:fs'
import path from 'node:path'
import { Readable } from 'node:stream'
import { pipeline } from 'node:stream/promises'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const destinationDir = path.join(root, 'resources', 'vcredist')
const destination = path.join(destinationDir, 'vc_redist.x64.exe')
const url = 'https://aka.ms/vs/17/release/vc_redist.x64.exe'

function fail(message) {
  console.error(`::error::${message}`)
  process.exit(1)
}

/*
 * CI runs inside PowerShell 7, whose module path is inherited by the Windows
 * PowerShell 5.1 child process. That makes 5.1 try to load Microsoft.PowerShell.Security
 * from the pwsh 7 module directory and fail. Run the full 5.1 executable with a
 * module path that only contains Windows PowerShell modules.
 */
function powershell(script) {
  const systemRoot = process.env.SystemRoot ?? process.env.windir ?? 'C:\\Windows'
  const executable = path.join(systemRoot, 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe')
  const modulePath = [
    path.join(systemRoot, 'System32', 'WindowsPowerShell', 'v1.0', 'Modules'),
    path.join(process.env.ProgramFiles ?? 'C:\\Program Files', 'WindowsPowerShell', 'Modules'),
  ].join(path.delimiter)
  return execFileSync(
    executable,
    ['-NoLogo', '-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-Command', script],
    {
      encoding: 'utf8',
      env: { ...process.env, PSModulePath: modulePath },
    },
  ).trim()
}

function verifySignature(file) {
  if (process.platform !== 'win32') {
    console.warn('[vcredist] skipping Authenticode verification: not running on Windows')
    return
  }
  const result = powershell(
    `$ErrorActionPreference = 'Stop'; ` +
      `$s = Get-AuthenticodeSignature -LiteralPath '${file.replace(/'/g, "''")}'; ` +
      `Write-Output ("{0}|{1}" -f $s.Status, $s.SignerCertificate.Subject)`,
  )
  const [status, subject] = result.split('|')
  if (status !== 'Valid' || !/O=Microsoft Corporation/.test(subject ?? '')) {
    fail(`vc_redist.x64.exe signature is not a valid Microsoft signature (${result})`)
  }
}

function fileVersion(file) {
  return powershell(
    `(Get-Item -LiteralPath '${file.replace(/'/g, "''")}').VersionInfo.FileVersion`,
  )
}

function sha256(file) {
  return createHash('sha256').update(fs.readFileSync(file)).digest('hex')
}

async function download(target) {
  const response = await fetch(url, { redirect: 'follow' })
  if (!response.ok || !response.body) fail(`download failed: HTTP ${response.status}`)
  const temporary = `${target}.download`
  await pipeline(Readable.fromWeb(response.body), fs.createWriteStream(temporary))
  fs.renameSync(temporary, target)
}

const force = process.argv.includes('--force')
fs.mkdirSync(destinationDir, { recursive: true })

if (fs.existsSync(destination) && !force) {
  verifySignature(destination)
  console.log(`[vcredist] already present: ${destination}`)
} else {
  console.log(`[vcredist] downloading ${url}`)
  await download(destination)
  verifySignature(destination)
  console.log(`[vcredist] signature verified`)
}

console.log(`[vcredist] version ${fileVersion(destination)}`)
console.log(`[vcredist] sha256 ${sha256(destination)}`)
console.log(`[vcredist] size ${fs.statSync(destination).size} bytes`)
