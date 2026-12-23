/*
 * Minimal static file server for the built frontend (dist/), with an SPA
 * fallback to index.html so the hash-router entry point resolves like it does
 * inside the Tauri asset protocol.
 */
import fs from 'node:fs'
import http from 'node:http'
import path from 'node:path'

const MIME = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript; charset=utf-8',
  '.mjs': 'text/javascript; charset=utf-8',
  '.css': 'text/css; charset=utf-8',
  '.json': 'application/json; charset=utf-8',
  '.png': 'image/png',
  '.jpg': 'image/jpeg',
  '.svg': 'image/svg+xml',
  '.ico': 'image/x-icon',
  '.woff': 'font/woff',
  '.woff2': 'font/woff2',
  '.ttf': 'font/ttf',
  '.webp': 'image/webp',
}

export function resolveFile(publicDir, pathname) {
  const root = path.resolve(publicDir)
  let decoded
  try {
    decoded = decodeURIComponent(pathname.split('?')[0] ?? '/')
  } catch {
    return path.join(root, 'index.html')
  }
  if (decoded.includes('\0')) return path.join(root, 'index.html')
  const candidates = []
  if (decoded === '/' || decoded.endsWith('/')) candidates.push(path.join(decoded, 'index.html'))
  else candidates.push(decoded, `${decoded}.html`, path.join(decoded, 'index.html'))
  for (const candidate of candidates) {
    // Resolve against the root and require the result to stay inside it. A
    // plain string prefix check would accept siblings like dist-evil/.
    const full = path.resolve(root, `.${path.sep}${candidate.replace(/^[/\\]+/, '')}`)
    const relative = path.relative(root, full)
    if (relative === '' || relative.startsWith('..') || path.isAbsolute(relative)) continue
    if (fs.existsSync(full) && fs.statSync(full).isFile()) return full
  }
  return path.join(root, 'index.html')
}

export function startStaticServer(publicDir) {
  const server = http.createServer((request, response) => {
    const file = resolveFile(publicDir, request.url ?? '/')
    const extension = path.extname(file).toLowerCase()
    response.writeHead(200, { 'content-type': MIME[extension] ?? 'application/octet-stream' })
    fs.createReadStream(file).pipe(response)
  })
  return new Promise((resolve) => {
    server.listen(0, '127.0.0.1', () => {
      resolve({ server, base: `http://127.0.0.1:${server.address().port}` })
    })
  })
}
