#!/usr/bin/env node
/*
 * Downloads the OCR model files listed in resources/ocr/models/manifest.json
 * and verifies their size and SHA-256. Files that already match are skipped.
 *
 * Set OCR_MODEL_BASE_URL to override the download source.
 */
import { createHash } from 'node:crypto'
import { Readable } from 'node:stream'
import { pipeline } from 'node:stream/promises'
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const modelsDir = path.join(root, 'resources', 'ocr', 'models')
const manifestPath = path.join(modelsDir, 'manifest.json')
const baseUrl =
  process.env.OCR_MODEL_BASE_URL ??
  'https://huggingface.co/inYourOwnBrowser/rapid-latex-ocr-onnx/resolve/main'

function fail(message) {
  console.error(`::error::${message}`)
  process.exit(1)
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
      console.warn(`[ocr] download attempt ${attempt} failed for ${url}: ${error.message}`)
      await new Promise((resolve) => setTimeout(resolve, 2000 * attempt))
    }
  }
  throw lastError
}

const manifest = JSON.parse(fs.readFileSync(manifestPath, 'utf8'))
for (const model of manifest.models) {
  const directory = path.join(modelsDir, model.id)
  fs.mkdirSync(directory, { recursive: true })
  for (const spec of model.files) {
    const target = path.join(directory, spec.name)
    if (matches(target, spec)) {
      console.log(`[ocr] ${model.id}/${spec.name}: already verified`)
      continue
    }
    const url = `${baseUrl}/${spec.name}`
    console.log(`[ocr] downloading ${spec.name} from ${url}`)
    await download(url, target)
    if (!matches(target, spec)) {
      fail(`${spec.name}: size or SHA-256 does not match the manifest`)
    }
    console.log(`[ocr] ${model.id}/${spec.name}: verified ${spec.sha256}`)
  }
}
console.log('[ocr] model files are present and verified')
