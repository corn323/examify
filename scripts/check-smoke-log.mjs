#!/usr/bin/env node
/*
 * Asserts the report written by the packaged-app smoke test (QUIZ_SMOKE=1).
 *
 * Usage: node scripts/check-smoke-log.mjs <smoke.log>
 */
import fs from 'node:fs'

const logPath = process.argv[2]
const expectedPlatform = process.argv[3]
if (!logPath) {
  console.error('usage: node scripts/check-smoke-log.mjs <smoke.log> [platform]')
  process.exit(1)
}
if (!fs.existsSync(logPath)) {
  console.error(`::error::smoke log not found: ${logPath}`)
  process.exit(1)
}
const text = fs.readFileSync(logPath, 'utf8')
const match = text.match(/^REPORT (.*)$/m)
if (!match) {
  console.error(`::error::smoke report missing from ${logPath}:\n${text}`)
  process.exit(1)
}

let report
try {
  report = JSON.parse(match[1])
} catch (error) {
  console.error(`::error::smoke report is not valid JSON: ${error}`)
  process.exit(1)
}

const failures = []
function check(label, condition, detail) {
  if (!condition) failures.push(`${label}: ${detail ?? JSON.stringify(report[label])}`)
}

check('hasApi', report.hasApi === true)
check(
  'platform',
  expectedPlatform ? report.platform === expectedPlatform : ['win32', 'darwin', 'linux'].includes(report.platform),
  `expected ${expectedPlatform ?? 'a known platform'}, got ${report.platform}`,
)
check('exception', report.exception === undefined)
check('themeToggle', typeof report.themeToggle === 'number' && report.themeToggle >= 1)
check('settingsLink', typeof report.settingsLink === 'number' && report.settingsLink >= 1)
check('titlebarOverflow', typeof report.titlebarOverflow === 'number' && report.titlebarOverflow <= 1)
check('bodyOverflowX', report.bodyOverflowX === false)
check('dragTopbar', report.dragTopbar === true)
check('dragSpacer', report.dragSpacer === true)
check('dragBrand', report.dragBrand === false)
check('dragNav', report.dragNav === false)
if (report.platform === 'darwin') {
  check('windowControls', report.windowControls === 0)
  check('dragControls', ['MISSING', false].includes(report.dragControls))
} else {
  check('windowControls', report.windowControls === 3)
  check('dragControls', report.dragControls === false)
}
check('maximizedAfterToggle', report.maximizedAfterToggle === true)
check('maximizedAfterRestore', report.maximizedAfterRestore === false)
check('maximizedEvents', String(report.maximizedEvents).includes('true'))
check('isMaximized', report.isMaximized === false)
check('doubleClickMaximized', typeof report.doubleClickMaximized === 'boolean')
if (report.platform === 'linux') {
  check('doubleClickMaximized (linux)', report.doubleClickMaximized === true)
}
check('unknownChannel', report.unknownChannel === 'UNKNOWN_CHANNEL')
check('invalidInput', report.invalidInput === 'INVALID_INPUT')
check('unsafeUrl', typeof report.unsafeUrl === 'string' && report.unsafeUrl.startsWith('rejected:'))
check('created', typeof report.created === 'number')
check('listed', typeof report.listed === 'number' && report.listed >= 1)
check('updated', typeof report.updated === 'number')
check('examCreated', typeof report.examCreated === 'number')
check('examItems', typeof report.examItems === 'number' && report.examItems >= 1)
check('examDeleted', report.examDeleted === true)
check('deleted', report.deleted === 1)
check('dbMs', typeof report.dbMs === 'number' && report.dbMs >= 0 && report.dbMs < 5000)
check('ocr', typeof report.ocr === 'string' && report.ocr.length > 0 && !report.ocr.startsWith('ERR'))
check('ocrElapsedMs', typeof report.ocrElapsedMs === 'number' && report.ocrElapsedMs > 0)
check('ocrProgress', report.ocrProgress === true)
check('cancel', report.cancel === 'OCR 工作已取消')
check('savedRecord', typeof report.savedRecord === 'number')
check('ocrHistory', typeof report.ocrHistory === 'number' && report.ocrHistory >= 1)
check('templates', typeof report.templates === 'number' && report.templates >= 1)

console.log(JSON.stringify(report, null, 2))
if (failures.length > 0) {
  for (const failure of failures) console.error(`::error::smoke check failed: ${failure}`)
  process.exit(1)
}
console.log('smoke report passed')
