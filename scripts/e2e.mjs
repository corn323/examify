#!/usr/bin/env node
/*
 * Functional E2E tests: drives the built frontend in Chromium with an
 * in-memory mock of the Tauri IPC bridge (persisted in localStorage so a
 * reload behaves like an app restart). Covers the question library, exam
 * editing/preview, DOCX export (including OMML), templates, backup UI and OCR
 * progress/cancel/error handling.
 *
 * Usage: node scripts/e2e.mjs   (run `pnpm build:renderer` first)
 */
import fs from 'node:fs'
import path from 'node:path'
import zlib from 'node:zlib'
import { fileURLToPath } from 'node:url'
import { chromium } from 'playwright'
import { startStaticServer } from './static-server.mjs'

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), '..')
const publicDir = path.join(root, 'dist')
const outputDir = path.join(root, '.smoke-e2e')

let failures = 0
let checks = 0
let browser = null

function check(condition, label) {
  checks += 1
  if (!condition) failures += 1
  console.log(`${condition ? 'PASS' : 'FAIL'} ${label}`)
}

function readZipEntries(buffer) {
  const data = Buffer.from(buffer)
  let eocdOffset = -1
  for (let i = data.length - 22; i >= 0; i -= 1) {
    if (data.readUInt32LE(i) === 0x06054b50) {
      eocdOffset = i
      break
    }
  }
  if (eocdOffset < 0) throw new Error('Not a zip file: EOCD not found')
  const entryCount = data.readUInt16LE(eocdOffset + 10)
  let offset = data.readUInt32LE(eocdOffset + 16)
  const entries = new Map()
  for (let i = 0; i < entryCount; i += 1) {
    if (data.readUInt32LE(offset) !== 0x02014b50) throw new Error('Bad central directory entry')
    const method = data.readUInt16LE(offset + 10)
    const compressedSize = data.readUInt32LE(offset + 20)
    const nameLength = data.readUInt16LE(offset + 28)
    const extraLength = data.readUInt16LE(offset + 30)
    const commentLength = data.readUInt16LE(offset + 32)
    const localOffset = data.readUInt32LE(offset + 42)
    const name = data.subarray(offset + 46, offset + 46 + nameLength).toString('utf-8')
    if (data.readUInt32LE(localOffset) !== 0x04034b50) throw new Error('Bad local header')
    const localNameLength = data.readUInt16LE(localOffset + 26)
    const localExtraLength = data.readUInt16LE(localOffset + 28)
    const dataStart = localOffset + 30 + localNameLength + localExtraLength
    const compressed = data.subarray(dataStart, dataStart + compressedSize)
    entries.set(name, method === 8 ? zlib.inflateRawSync(compressed) : Buffer.from(compressed))
    offset += 46 + nameLength + extraLength + commentLength
  }
  return entries
}

function richText(value) {
  return { version: 1, blocks: [{ type: 'text', text: value }] }
}

function defaultSettings() {
  return {
    version: 1,
    page: { size: 'A4', orientation: 'portrait', marginTop: 20, marginRight: 18, marginBottom: 20, marginLeft: 18 },
    headerFooter: { headerEnabled: false, headerText: '', footerEnabled: true, footerText: '', showPageNumber: true },
    typography: { fontFamily: '標楷體', titleSize: 20, bodySize: 12, optionSize: 12, lineSpacing: 1.5, paragraphSpacing: 6, questionSpacing: 10 },
    layout: { questionNumberStyle: 'arabic-dot', optionLabelStyle: 'alpha', optionsPerRow: 2, showPoints: false, showAnswers: false, indentOptions: true, sectionHeading: '' },
    info: { schoolName: '', subject: '', grade: '', className: '', examTitle: '考試試卷', examDate: '', instructions: '', showStudentName: true, showSeatNumber: true },
  }
}

function seedQuestion(id, stem, extra = {}) {
  const timestamp = new Date(Date.UTC(2026, 0, id)).toISOString()
  return {
    id,
    legacyId: null,
    type: 'fill_blank',
    stem: richText(stem),
    options: [],
    answer: { kind: 'text', value: 'x' },
    explanation: null,
    tags: [],
    subjectId: null,
    createdAt: timestamp,
    updatedAt: timestamp,
    ...extra,
  }
}

function seedExam(id, title, items, settings = defaultSettings()) {
  return {
    id,
    title,
    templateId: null,
    settings,
    items: items.map((snapshot, index) => ({
      id: id * 1000 + index,
      examId: id,
      orderIndex: index,
      questionId: null,
      points: null,
      snapshot,
    })),
    createdAt: new Date().toISOString(),
    updatedAt: new Date().toISOString(),
  }
}

/*
 * Runs inside the page before the app boots. Must stay self-contained: it is
 * serialized and re-created on every navigation.
 */
function mockApi(seed) {
  const STORAGE_KEY = 'examify-e2e'
  const now = () => new Date().toISOString()
  const emptyState = () => ({
    questions: [],
    exams: [],
    templates: [],
    backups: [],
    settings: {},
    ocrHistory: [],
    nextQuestionId: 1,
    nextExamId: 1,
    nextTemplateId: 1,
    nextOcrRecordId: 1,
  })

  const read = () => {
    try {
      const value = localStorage.getItem(STORAGE_KEY)
      return value ? JSON.parse(value) : null
    } catch {
      return null
    }
  }
  const persist = () => {
    try {
      localStorage.setItem(STORAGE_KEY, JSON.stringify(state))
    } catch {
      // ignore quota/security errors
    }
  }
  let state = read()
  if (!state) {
    state = Object.assign(emptyState(), seed ?? {})
    persist()
  }

  const listeners = new Map()
  const emit = (event, payload) => {
    for (const listener of listeners.get(event) ?? []) listener(payload)
  }
  const ok = (data) => ({ ok: true, data })
  const fail = (code, message) => ({ ok: false, error: { code, message } })
  const clone = (value) => JSON.parse(JSON.stringify(value))
  const delay = (ms) => new Promise((resolve) => setTimeout(resolve, ms))
  const cancelled = new Set()
  window.__mockSavedFiles = []
  window.__mockCalls = []
  window.__mockRestored = null

  const findQuestion = (id) => state.questions.find((question) => question.id === id)
  const normalizeItems = (examId, items) =>
    items.map((item, index) => ({
      id: examId * 1000 + index,
      examId,
      orderIndex: index,
      questionId: item.questionId ?? null,
      points: item.points ?? null,
      snapshot: clone(item.snapshot),
    }))

  window.api = {
    platform: 'win32',
    on(event, listener) {
      if (!listeners.has(event)) listeners.set(event, new Set())
      listeners.get(event).add(listener)
      return () => listeners.get(event)?.delete(listener)
    },
    async invoke(channel, input) {
      window.__mockCalls.push(channel)
      switch (channel) {
        case 'app:info':
          return ok({
            name: 'Examify Studio',
            version: '4.0.0',
            platform: 'win32',
            databasePath: 'C:/mock/quiz_generator.db',
            userDataPath: 'C:/mock',
            tauri: '2.13.1',
            rust: '',
            webview: 'mock',
          })
        case 'window:is-maximized':
          return ok(false)
        case 'window:toggle-maximize':
          return ok(false)
        case 'window:minimize':
        case 'window:close':
          return ok(null)
        case 'settings:get':
          return ok(state.settings[input?.key] ?? null)
        case 'settings:set':
          state.settings[input.key] = input.value
          persist()
          return ok(null)
        case 'taxonomy:list':
          return ok({ subjects: [{ id: 1, name: '數學' }], tags: [{ id: 1, name: '代數' }] })
        case 'questions:list': {
          const filter = input ?? {}
          let rows = state.questions.slice()
          if (filter.search) {
            const query = String(filter.search).toLowerCase()
            rows = rows.filter((row) => JSON.stringify(row).toLowerCase().includes(query))
          }
          if (filter.type) rows = rows.filter((row) => row.type === filter.type)
          if (filter.tag) rows = rows.filter((row) => row.tags.includes(filter.tag))
          if (filter.subjectId != null) rows = rows.filter((row) => row.subjectId === filter.subjectId)
          rows.sort((a, b) => (filter.sort === 'oldest' ? a.id - b.id : b.id - a.id))
          const offset = filter.offset ?? 0
          const limit = filter.limit ?? 50
          return ok({ items: rows.slice(offset, offset + limit).map(clone), total: rows.length, offset, limit })
        }
        case 'questions:get':
          return ok(clone(findQuestion(input.id) ?? null))
        case 'questions:create': {
          const question = {
            id: state.nextQuestionId++,
            legacyId: null,
            ...clone(input),
            createdAt: now(),
            updatedAt: now(),
          }
          state.questions.push(question)
          persist()
          return ok(clone(question))
        }
        case 'questions:update': {
          const question = findQuestion(input.id)
          if (!question) return fail('NOT_FOUND', '找不到題目')
          Object.assign(question, clone(input.data), { updatedAt: now() })
          persist()
          return ok(clone(question))
        }
        case 'questions:delete': {
          const ids = new Set(input.ids)
          const before = state.questions.length
          state.questions = state.questions.filter((question) => !ids.has(question.id))
          persist()
          return ok({ deleted: before - state.questions.length })
        }
        case 'questions:stats': {
          const byType = { multiple_choice: 0, true_false: 0, fill_blank: 0, short_answer: 0 }
          for (const question of state.questions) byType[question.type] += 1
          const tags = new Set(state.questions.flatMap((question) => question.tags))
          const subjects = new Set(state.questions.map((question) => question.subjectId).filter((id) => id != null))
          return ok({
            total: state.questions.length,
            byType,
            tagCount: tags.size,
            subjectCount: subjects.size,
            recentQuestions: state.questions.slice(-5).reverse().map(clone),
          })
        }
        case 'exams:list':
          return ok(
            state.exams.map((exam) => ({
              id: exam.id,
              title: exam.title,
              templateId: exam.templateId,
              itemCount: exam.items.length,
              createdAt: exam.createdAt,
              updatedAt: exam.updatedAt,
            })),
          )
        case 'exams:get':
          return ok(clone(state.exams.find((exam) => exam.id === input.id) ?? null))
        case 'exams:create': {
          const exam = {
            id: state.nextExamId++,
            title: input.title,
            templateId: input.templateId ?? null,
            settings: clone(input.settings),
            items: normalizeItems(state.nextExamId - 1, input.items ?? []),
            createdAt: now(),
            updatedAt: now(),
          }
          state.exams.push(exam)
          persist()
          return ok(clone(exam))
        }
        case 'exams:update': {
          const exam = state.exams.find((entry) => entry.id === input.id)
          if (!exam) return fail('NOT_FOUND', '找不到考卷')
          exam.title = input.data.title
          exam.templateId = input.data.templateId ?? null
          exam.settings = clone(input.data.settings)
          exam.items = normalizeItems(exam.id, input.data.items ?? [])
          exam.updatedAt = now()
          persist()
          return ok(clone(exam))
        }
        case 'exams:delete':
          state.exams = state.exams.filter((exam) => exam.id !== input.id)
          persist()
          return ok(null)
        case 'exams:duplicate': {
          const source = state.exams.find((exam) => exam.id === input.id)
          if (!source) return fail('NOT_FOUND', '找不到考卷')
          const copy = clone(source)
          copy.id = state.nextExamId++
          copy.title = `${source.title}（複本）`
          copy.items = normalizeItems(copy.id, source.items)
          state.exams.push(copy)
          persist()
          return ok(clone(copy))
        }
        case 'templates:list':
          return ok(state.templates.map(clone))
        case 'templates:create': {
          const template = {
            id: state.nextTemplateId++,
            ...clone(input),
            createdAt: now(),
            updatedAt: now(),
          }
          state.templates.push(template)
          persist()
          return ok(clone(template))
        }
        case 'templates:update': {
          const template = state.templates.find((entry) => entry.id === input.id)
          if (!template) return fail('NOT_FOUND', '找不到範本')
          Object.assign(template, clone(input.data), { updatedAt: now() })
          persist()
          return ok(clone(template))
        }
        case 'templates:set-default':
          for (const template of state.templates) template.isDefault = template.id === input.id
          persist()
          return ok(null)
        case 'templates:delete':
          state.templates = state.templates.filter((template) => template.id !== input.id)
          persist()
          return ok(null)
        case 'files:save': {
          window.__mockSavedFiles.push({
            name: input.defaultName,
            data: Array.from(input.data),
          })
          return ok({ path: `C:/mock/${input.defaultName}` })
        }
        case 'files:read-asset':
          return ok({
            name: 'asset.png',
            mimeType: 'image/png',
            data: new Uint8Array([137, 80, 78, 71, 13, 10, 26, 10]),
          })
        case 'files:open-image': {
          const canvas = document.createElement('canvas')
          canvas.width = 240
          canvas.height = 90
          const context = canvas.getContext('2d')
          context.fillStyle = '#ffffff'
          context.fillRect(0, 0, 240, 90)
          context.fillStyle = '#000000'
          context.fillRect(30, 20, 170, 40)
          const blob = await new Promise((resolve) => canvas.toBlob(resolve, 'image/png'))
          return ok({
            name: 'formula.png',
            mimeType: 'image/png',
            data: new Uint8Array(await blob.arrayBuffer()),
          })
        }
        case 'files:open-json':
          return ok(null)
        case 'backup:list':
          return ok(state.backups.map(clone))
        case 'backup:create': {
          const backup = {
            fileName: `backup-${state.backups.length + 1}.db`,
            path: `C:/mock/backups/backup-${state.backups.length + 1}.db`,
            sizeBytes: 4096,
            createdAt: now(),
          }
          state.backups.push(backup)
          persist()
          return ok(clone(backup))
        }
        case 'backup:restore':
          window.__mockRestored = input.path
          return ok(null)
        case 'backup:legacy-status':
          return ok({ foundPath: null, migratedAt: null, candidates: [] })
        case 'ocr:models':
          return ok([])
        case 'ocr:history':
          return ok(state.ocrHistory.slice(0, input?.limit ?? 10).map(clone))
        case 'ocr:save-record': {
          const record = {
            id: state.nextOcrRecordId++,
            assetId: null,
            latex: input.latex,
            engine: 'mock',
            modelVersion: 'e2e',
            elapsedMs: input.elapsedMs,
            createdAt: now(),
          }
          state.ocrHistory.unshift(record)
          persist()
          return ok(clone(record))
        }
        case 'ocr:cancel':
          cancelled.add(input.taskId)
          return ok(null)
        case 'ocr:recognize': {
          const taskId = input.taskId
          const slow = localStorage.getItem('examify-e2e-ocr-slow') === '1'
          if (localStorage.getItem('examify-e2e-ocr-error') === '1') {
            emit('ocr:progress', { taskId, stage: 'error', message: '模擬的 OCR 錯誤' })
            return fail('OCR_ENGINE_ERROR', '模擬的 OCR 錯誤')
          }
          emit('ocr:progress', { taskId, stage: 'preprocessing', step: 0, maxSteps: 3 })
          for (let step = 1; step <= 3; step += 1) {
            await delay(slow ? 350 : 25)
            if (cancelled.has(taskId)) {
              cancelled.delete(taskId)
              emit('ocr:progress', { taskId, stage: 'cancelled' })
              return fail('OCR_CANCELLED', 'OCR 工作已取消')
            }
            emit('ocr:progress', { taskId, stage: 'recognizing', step, maxSteps: 3 })
          }
          emit('ocr:progress', { taskId, stage: 'done' })
          return ok({ taskId, latex: '\\frac{a}{b}', elapsedMs: 95, modelVersion: 'e2e' })
        }
        default:
          return ok(null)
      }
    },
  }
}

async function newPage(browser, base, seed) {
  const context = await browser.newContext({ viewport: { width: 1440, height: 920 } })
  await context.addInitScript(mockApi, seed ?? null)
  const page = await context.newPage()
  const consoleErrors = []
  page.on('console', (message) => {
    if (message.type() === 'error') consoleErrors.push(message.text())
  })
  page.on('pageerror', (error) => consoleErrors.push(String(error)))
  return { context, page, consoleErrors, base }
}

async function scenarioQuestions(page, base) {
  await page.goto(`${base}/#/questions/new`)
  await page.locator('.question-form').waitFor()
  await page.locator('.form-section').first().locator('textarea.block-textarea').fill('E2E 題幹：解 x^2 = 4')
  const optionEditors = page.locator('.option-row .option-editor textarea')
  await optionEditors.nth(0).fill('x = 2')
  await optionEditors.nth(1).fill('x = -2')
  const answerBoxes = page.locator('.option-row .option-label input[type=checkbox]')
  await answerBoxes.nth(0).check()
  await answerBoxes.nth(1).check()
  await page.getByRole('button', { name: '儲存題目' }).click()
  await page.waitForURL(/\/#\/questions$/)

  await page.locator('.search-input').fill('E2E 題幹')
  await page.waitForFunction(() => document.querySelectorAll('.question-row').length === 1)
  check((await page.locator('.question-row').count()) === 1, 'question created and found by search')

  await page.locator('.question-row').first().getByTitle('編輯').click()
  await page.waitForURL(/\/#\/questions\/\d+$/)
  await page.locator('textarea.block-textarea').first().fill('E2E 題幹（已編輯）')
  await page.getByRole('button', { name: '儲存變更' }).first().click()
  await page.waitForURL(/\/#\/questions$/)
  await page.locator('.search-input').fill('已編輯')
  await page.waitForFunction(() => document.querySelectorAll('.question-row').length === 1)
  check((await page.locator('.question-row').count()) === 1, 'question edited and searchable by new text')

  await page.locator('.question-row').first().getByTitle('刪除').click()
  await page.locator('.confirm-box').getByRole('button', { name: '刪除' }).click()
  await page.waitForFunction(() => document.querySelectorAll('.question-row').length === 0)
  check((await page.locator('.question-row').count()) === 0, 'question deleted after confirmation')
}

async function scenarioExam(page, base) {
  await page.goto(`${base}/#/questions`)
  await page.locator('.question-row').first().waitFor()
  const rowBoxes = page.locator('.question-row .row-checkbox')
  await rowBoxes.nth(0).check()
  await rowBoxes.nth(1).check()
  await page.getByRole('button', { name: '建立考卷' }).click()
  await page.waitForURL(/\/#\/exams\/\d+$/)
  await page.locator('.item-card').first().waitFor()
  check((await page.locator('.item-card').count()) === 2, 'exam created from selected questions')

  const firstTitle = await page.locator('.item-card .item-stem').first().innerText()
  await page.locator('.item-card').first().getByTitle('下移').click()
  const newFirstTitle = await page.locator('.item-card .item-stem').first().innerText()
  check(firstTitle !== newFirstTitle, 'exam item order changed with the down control')

  await page.locator('.item-card').first().getByTitle('編輯內容').click()
  await page.locator('.modal-panel textarea.block-textarea').first().fill('考卷內編輯後的題幹')
  await page.getByRole('button', { name: '套用', exact: true }).click()
  await page.locator('.modal-panel').waitFor({ state: 'detached' })
  check((await page.locator('.item-card .item-stem').first().innerText()).includes('考卷內編輯後的題幹'), 'exam item content edited in place')

  await page.getByRole('button', { name: '預覽與匯出' }).click()
  await page.locator('.preview-page').first().waitFor()
  check((await page.locator('.preview-page').count()) >= 1, 'exam preview renders paper pages')

  await page.getByRole('button', { name: /匯出 DOCX/ }).click()
  await page.waitForFunction(() => window.__mockSavedFiles.length > 0)
  const saved = await page.evaluate(() => window.__mockSavedFiles.at(-1))
  const entries = readZipEntries(Uint8Array.from(saved.data))
  const documentXml = entries.get('word/document.xml')?.toString('utf-8') ?? ''
  check(saved.name.endsWith('.docx'), 'DOCX export saved through the file bridge')
  check(documentXml.includes('<m:oMath'), 'exported DOCX contains editable OMML math')
}

async function scenarioMultiPage(page, base) {
  await page.goto(`${base}/#/exams/1`)
  await page.getByRole('button', { name: '預覽與匯出' }).click()
  await page.waitForFunction(() => document.querySelectorAll('.preview-page').length >= 2, undefined, { timeout: 15000 })
  const pages = await page.locator('.preview-page').count()
  check(pages >= 2, `multi-page preview paginates (${pages} pages)`)
}

async function scenarioTemplates(page, base) {
  await page.goto(`${base}/#/templates`)
  await page.getByRole('button', { name: '建立範本' }).click()
  const modal = page.locator('.modal-panel')
  await modal.locator('input.input').first().fill('E2E 範本')
  await modal.getByRole('button', { name: '建立範本' }).click()
  await page.locator('.template-card').first().waitFor()
  check((await page.locator('.template-card').count()) === 1, 'template created')

  await page.locator('.template-card').first().getByRole('button', { name: '編輯' }).click()
  await page.locator('.modal-panel input.input').first().fill('E2E 範本（改名）')
  await page.getByRole('button', { name: '儲存變更' }).click()
  await page.waitForFunction(() => document.querySelector('.template-name')?.textContent?.includes('改名'))
  check((await page.locator('.template-name').first().innerText()).includes('改名'), 'template renamed')
}

async function scenarioBackupAndRestart(page, base) {
  await page.goto(`${base}/#/settings`)
  await page.getByRole('button', { name: /建立備份/ }).click()
  await page.locator('.backup-row').first().waitFor()
  check(true, 'backup created through the settings page')

  await page.getByRole('button', { name: '收合備份' }).click()
  await page.getByRole('button', { name: '選擇備份' }).click()
  await page.getByRole('button', { name: '還原這份備份' }).first().click()
  await page.locator('.confirm-box').getByRole('button', { name: /還原並重新啟動/ }).click()
  await page.waitForFunction(() => window.__mockRestored !== null)
  const restored = await page.evaluate(() => window.__mockRestored)
  check(typeof restored === 'string' && restored.includes('backup-1.db'), 'restore invoked with the chosen backup path')

  await page.goto(`${base}/#/questions`)
  await page.locator('.question-row').first().waitFor()
  const before = await page.locator('.question-row').count()
  await page.reload()
  await page.locator('.question-row').first().waitFor()
  const after = await page.locator('.question-row').count()
  check(before === after && before > 0, `question data survives a reload (${after} rows)`)
}

async function scenarioRouter(page, base) {
  await page.goto(`${base}/#/questions`)
  await page.locator('.question-row').first().waitFor()
  await page.locator('.question-row').first().getByTitle('編輯').click()
  await page.waitForURL(/\/#\/questions\/\d+$/)
  check(true, 'hash router opens a parameterized route')

  await page.goBack()
  await page.waitForURL(/\/#\/questions$/)
  await page.locator('.search-input').waitFor()
  check(true, 'browser back returns to the previous route')

  await page.goForward()
  await page.waitForURL(/\/#\/questions\/\d+$/)
  await page.locator('.question-form').waitFor()
  check(true, 'browser forward restores the detail route')

  await page.goto(`${base}/#/this-route-does-not-exist`)
  await page.locator('.empty-state-title').filter({ hasText: '找不到這個頁面' }).waitFor()
  check(page.url().endsWith('#/this-route-does-not-exist'), 'unknown hash routes render the not-found page')
}

async function scenarioOcr(page, base) {
  await page.goto(`${base}/#/ocr`)
  await page.getByRole('button', { name: /匯入圖片/ }).click()
  await page.locator('.selection-box').waitFor()
  await page.getByRole('button', { name: /開始辨識/ }).click()
  await page.waitForFunction(() => document.querySelector('.latex-area')?.value?.length > 0)
  const latex = await page.locator('.latex-area').inputValue()
  check(latex.includes('\\frac{a}{b}'), 'OCR result fills the LaTeX editor')

  await page.evaluate(() => localStorage.setItem('examify-e2e-ocr-slow', '1'))
  await page.getByRole('button', { name: /開始辨識/ }).click()
  await page.locator('.progress-block').waitFor()
  check(true, 'OCR progress is shown while recognizing')
  await page.getByRole('button', { name: '取消' }).click()
  await page.locator('.ocr-error').waitFor()
  check((await page.locator('.ocr-error').innerText()).includes('OCR 工作已取消'), 'OCR cancel surfaces the cancellation message')

  await page.evaluate(() => {
    localStorage.setItem('examify-e2e-ocr-slow', '0')
    localStorage.setItem('examify-e2e-ocr-error', '1')
  })
  await page.getByRole('button', { name: /開始辨識/ }).click()
  await page.waitForFunction(() => document.querySelector('.ocr-error')?.textContent?.includes('模擬的 OCR 錯誤'))
  check(true, 'OCR engine errors are shown to the user')
  await page.evaluate(() => localStorage.setItem('examify-e2e-ocr-error', '0'))
}

function multiPageSeed() {
  const longStem = '這一題的題幹很長，用來佔滿版面。'.repeat(30)
  const items = []
  for (let index = 0; index < 14; index += 1) {
    items.push({
      stem: richText(`${index + 1}. ${longStem}`),
      type: 'fill_blank',
      options: [],
      answer: { kind: 'text', value: 'x' },
    })
  }
  const settings = defaultSettings()
  settings.page.size = 'A5'
  return { exams: [seedExam(1, '多頁考卷', items, settings)], nextExamId: 2 }
}

async function main() {
  if (!fs.existsSync(path.join(publicDir, 'index.html'))) {
    console.error('missing dist; run pnpm build:renderer first')
    process.exit(1)
  }
  fs.mkdirSync(outputDir, { recursive: true })
  const { server, base } = await startStaticServer(publicDir)
  browser = await chromium.launch()

  const mathStem = (label) => ({
    version: 1,
    blocks: [
      { type: 'text', text: label },
      { type: 'inline_math', latex: '\\frac{a}{b}' },
    ],
  })
  const seeds = {
    questions: { questions: [seedQuestion(1, '既有題目：a + b')], nextQuestionId: 2 },
    exam: {
      questions: [
        seedQuestion(1, 'ignored', { stem: mathStem('第一題：化簡 ') }),
        seedQuestion(2, 'ignored', { stem: mathStem('第二題：化簡 ') }),
        seedQuestion(3, 'ignored', { stem: mathStem('第三題：化簡 ') }),
      ],
      nextQuestionId: 4,
      templates: [
        { id: 1, name: 'E2E 範本', settings: defaultSettings(), isDefault: true, createdAt: new Date().toISOString(), updatedAt: new Date().toISOString() },
      ],
      nextTemplateId: 2,
    },
    multipage: multiPageSeed(),
    router: { questions: [seedQuestion(1, 'router 測試題目')], nextQuestionId: 2 },
    'backup-restart': {
      questions: [seedQuestion(1, '重啟後仍在的題目')],
      nextQuestionId: 2,
      backups: [{ fileName: 'backup-1.db', path: 'C:/mock/backups/backup-1.db', sizeBytes: 4096, createdAt: new Date().toISOString() }],
    },
  }

  const scenarios = [
    ['questions', scenarioQuestions],
    ['exam', scenarioExam],
    ['multipage', scenarioMultiPage],
    ['templates', scenarioTemplates],
    ['router', scenarioRouter],
    ['backup-restart', scenarioBackupAndRestart],
    ['ocr', scenarioOcr],
  ]

  for (const [name, scenario] of scenarios) {
    const { context, page, consoleErrors } = await newPage(browser, base, seeds[name] ?? null)
    try {
      await scenario(page, base)
    } catch (error) {
      failures += 1
      console.log(`FAIL ${name} scenario threw: ${error}`)
      try {
        console.log(`  url: ${page.url()}`)
        const text = await page.locator('body').innerText()
        console.log(`  body: ${text.replace(/\s+/g, ' ').slice(0, 400)}`)
        await page.screenshot({ path: path.join(outputDir, `failure-${name}.png`) })
      } catch {
        // diagnostics are best effort
      }
    }
    check(consoleErrors.length === 0, `${name} scenario has no console errors${consoleErrors.length ? ` (${consoleErrors[0]})` : ''}`)
    await context.close()
  }

  await browser.close()
  server.close()
  console.log(failures === 0 ? `E2E passed (${checks} checks)` : `E2E failed: ${failures} problem(s) out of ${checks} checks`)
  process.exit(failures === 0 ? 0 : 1)
}

main().catch((error) => {
  console.error(error)
  process.exit(1)
})
