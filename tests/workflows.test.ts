import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'

function workflow(name: string): string {
  return readFileSync(new URL(`../.github/workflows/${name}`, import.meta.url), 'utf8')
}

function linuxPackageDependencies(source: string): string {
  const line = source
    .split(/\r?\n/)
    .map((entry) => entry.trim())
    .find((entry) => entry.includes('apt-get install') && entry.includes('xvfb'))
  if (!line) throw new Error('no Linux package dependency line with xvfb')
  return line
}

describe('release workflow parity with CI', () => {
  const ci = workflow('ci.yml')
  const release = workflow('release.yml')

  it('installs the same Linux tools needed by the packaged smoke test', () => {
    const ciLine = linuxPackageDependencies(ci)
    const releaseLine = linuxPackageDependencies(release)
    for (const tool of ['xvfb', 'openbox']) {
      expect(ciLine).toContain(tool)
      expect(releaseLine).toContain(tool)
    }
    expect(releaseLine).toBe(ciLine)
  })

  it('keeps the packaged smoke and bundle verification in the release pipeline', () => {
    expect(release).toContain('node scripts/run-packaged-smoke.mjs')
    expect(release).toContain('node scripts/verify-bundle.mjs')
  })

  it('uses the same Node and pnpm versions as CI', () => {
    for (const pin of ["NODE_VERSION: '24'", "PNPM_VERSION: '10.26.2'"]) {
      expect(ci).toContain(pin)
      expect(release).toContain(pin)
    }
  })

  it('keeps the four platform package matrix entries', () => {
    for (const target of [
      'x86_64-pc-windows-msvc',
      'x86_64-apple-darwin',
      'aarch64-apple-darwin',
      'x86_64-unknown-linux-gnu',
    ]) {
      expect(release).toContain(target)
    }
  })
})
