/*
 * UI smoke test: serves the generated frontend and drives it with Playwright at
 * the supported desktop sizes in both themes, checking layout invariants and
 * saving screenshots to .smoke-ui.
 */
import fs from 'node:fs'
import path from 'node:path'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'
import { startStaticServer } from './static-server.mjs'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const publicDir = path.join(root, 'dist')
const outputDir = path.join(root, '.smoke-ui')

const SIZES = [
  [1440, 920],
  [1280, 800],
  [1100, 720],
]
const THEMES = ['dark', 'light']
const ROUTES = [
  ['home', '/'],
  ['questions', '/questions'],
  ['question-editor', '/questions/new'],
  ['question-detail', '/questions/1'],
  ['exams', '/exams'],
  ['exam-detail', '/exams/1'],
  ['templates', '/templates'],
  ['ocr', '/ocr'],
  ['settings', '/settings'],
  ['introduction', '/introduction'],
  ['not-found', '/this-route-does-not-exist'],
]

const mockApi = `
  (function () {
    const currentTheme = () => { try { return localStorage.getItem('app_theme') || 'dark' } catch (e) { return 'dark' } };
    const ok = (data) => ({ ok: true, data });
    window.api = {
      platform: 'win32',
      invoke: async function (channel, input) {
        switch (channel) {
          case 'app:info': return ok({ name: 'Examify Studio', version: '4.0.0', platform: 'win32', databasePath: 'C:/mock/quiz_generator.db', userDataPath: 'C:/mock', tauri: '2.13.1', rust: '', webview: 'mock' });
          case 'questions:list': return ok({ items: [], total: 0, offset: 0, limit: 50 });
          case 'questions:stats': return ok({ total: 0, byType: { multiple_choice: 0, true_false: 0, fill_blank: 0, short_answer: 0 }, tagCount: 0, subjectCount: 0, recentQuestions: [] });
          case 'taxonomy:list': return ok({ subjects: [], tags: [] });
          case 'exams:list': return ok([]);
          case 'templates:list': return ok([]);
          case 'settings:get': return ok(input && input.key === 'app_theme' ? currentTheme() : null);
          case 'ocr:models': return ok([]);
          case 'ocr:history': return ok([]);
          case 'backup:list': return ok([]);
          case 'backup:legacy-status': return ok({ foundPath: null, migratedAt: null, candidates: [] });
          case 'window:is-maximized': return ok(false);
          default: return ok(null);
        }
      },
      on: function () { return function () {}; },
    };
  })();
`

async function main() {
  if (!fs.existsSync(path.join(publicDir, 'index.html'))) {
    console.error('missing dist; run pnpm build:renderer first')
    process.exit(1)
  }
  fs.mkdirSync(outputDir, { recursive: true })
  const { server, base } = await startStaticServer(publicDir)
  const browser = await chromium.launch()
  let failures = 0

  for (const [width, height] of SIZES) {
    for (const theme of THEMES) {
      const context = await browser.newContext({ viewport: { width, height }, colorScheme: theme })
      await context.addInitScript(mockApi)
      await context.addInitScript(`try { localStorage.setItem('app_theme', ${JSON.stringify(theme)}) } catch (e) {}`)
      const page = await context.newPage()
      const consoleErrors = []
      page.on('console', (message) => {
        if (message.type() === 'error') consoleErrors.push(message.text())
      })
      page.on('pageerror', (error) => consoleErrors.push(String(error)))

      for (const [name, route] of ROUTES) {
        // The app uses a hash router; the theme query stays on the real URL so
        // the pre-render theme script can read it from location.search.
        await page.goto(`${base}/?theme=${theme}#${route}`, { waitUntil: 'networkidle' })
        await page.waitForTimeout(400)
        const checks = await page.evaluate(() => {
          const bar = document.querySelector('.topbar')
          return {
            theme: document.documentElement.dataset.theme,
            topbar: Boolean(bar),
            topbarOverflow: bar ? bar.scrollWidth - bar.clientWidth : -1,
            windowControls: document.querySelectorAll('.window-controls .window-control').length,
            overflowX: document.documentElement.scrollWidth > document.documentElement.clientWidth,
            scrollbarWidth: getComputedStyle(document.documentElement).scrollbarWidth,
            appMain: Boolean(document.querySelector('.app-main')),
          }
        })
        const problems = []
        if (!checks.topbar) problems.push('missing topbar')
        if (checks.topbarOverflow > 0) problems.push(`topbar overflow ${checks.topbarOverflow}`)
        if (checks.overflowX) problems.push('horizontal overflow')
        if (checks.scrollbarWidth !== 'none') problems.push(`scrollbar width ${checks.scrollbarWidth}`)
        if (checks.windowControls !== 3) problems.push(`window controls ${checks.windowControls}`)
        if (!checks.appMain) problems.push('missing app-main')
        if (checks.theme !== theme) problems.push(`theme ${checks.theme}`)
        if (problems.length) failures += 1
        console.log(
          `${problems.length ? 'FAIL' : 'PASS'} ${width}x${height} ${theme} ${name}${problems.length ? ' :: ' + problems.join(', ') : ''}`,
        )
        await page.screenshot({ path: path.join(outputDir, `${width}x${height}-${theme}-${name}.png`) })
      }
      for (const message of consoleErrors) {
        failures += 1
        console.log(`FAIL console ${width}x${height} ${theme}: ${message}`)
      }
      await context.close()
    }
  }

  await browser.close()
  server.close()
  console.log(failures === 0 ? 'UI smoke passed' : `UI smoke failed: ${failures} problem(s)`)
  process.exit(failures === 0 ? 0 : 1)
}

main().catch((error) => {
  console.error(error)
  process.exit(1)
})
