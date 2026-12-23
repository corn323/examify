<script lang="ts">
  import type { ExamSettings } from '@/shared/exam'
  import { FONT_OPTIONS } from '@/shared/exam'

  let { settings = $bindable() }: { settings: ExamSettings } = $props()
</script>

<div class="settings-panel">
  <details open class="settings-group">
    <summary class="settings-summary">考卷資訊</summary>
    <div class="settings-body">
      <div class="field">
        <label class="field-label" for="settings-school">學校名稱</label>
        <input id="settings-school" bind:value={settings.info.schoolName} class="input" placeholder="例如：臺中市立某某國民中學" />
      </div>
      <div class="field">
        <label class="field-label" for="settings-exam-title">考試名稱</label>
        <input id="settings-exam-title" bind:value={settings.info.examTitle} class="input" placeholder="例如：第一次段考數學科" />
      </div>
      <div class="grid-2">
        <div class="field">
          <label class="field-label" for="settings-subject">科目</label>
          <input id="settings-subject" bind:value={settings.info.subject} class="input" />
        </div>
        <div class="field">
          <label class="field-label" for="settings-grade">年級</label>
          <input id="settings-grade" bind:value={settings.info.grade} class="input" />
        </div>
        <div class="field">
          <label class="field-label" for="settings-class">班級</label>
          <input id="settings-class" bind:value={settings.info.className} class="input" />
        </div>
        <div class="field">
          <label class="field-label" for="settings-date">考試日期</label>
          <input id="settings-date" bind:value={settings.info.examDate} class="input" placeholder="例如：2026-12-10" />
        </div>
      </div>
      <div class="field">
        <label class="field-label" for="settings-instructions">考試說明</label>
        <textarea id="settings-instructions" bind:value={settings.info.instructions} class="textarea" rows="2" placeholder="作答注意事項…"></textarea>
      </div>
      <div class="row checks">
        <label class="check"><input bind:checked={settings.info.showStudentName} type="checkbox" /> 姓名欄</label>
        <label class="check"><input bind:checked={settings.info.showSeatNumber} type="checkbox" /> 座號欄</label>
      </div>
    </div>
  </details>

  <details class="settings-group">
    <summary class="settings-summary">頁面</summary>
    <div class="settings-body">
      <div class="grid-2">
        <div class="field">
          <label class="field-label" for="settings-paper-size">紙張尺寸</label>
          <select id="settings-paper-size" bind:value={settings.page.size} class="select">
            <option value="A4">A4</option>
            <option value="A5">A5</option>
            <option value="Letter">Letter</option>
          </select>
        </div>
        <div class="field">
          <label class="field-label" for="settings-orientation">方向</label>
          <select id="settings-orientation" bind:value={settings.page.orientation} class="select">
            <option value="portrait">直向</option>
            <option value="landscape">橫向</option>
          </select>
        </div>
      </div>
      <div class="field">
        <span class="field-label">邊界（mm）</span>
        <div class="grid-4">
          <label class="mini-field">上<input bind:value={settings.page.marginTop} class="input" type="number" min="0" max="80" /></label>
          <label class="mini-field">下<input bind:value={settings.page.marginBottom} class="input" type="number" min="0" max="80" /></label>
          <label class="mini-field">左<input bind:value={settings.page.marginLeft} class="input" type="number" min="0" max="80" /></label>
          <label class="mini-field">右<input bind:value={settings.page.marginRight} class="input" type="number" min="0" max="80" /></label>
        </div>
      </div>
    </div>
  </details>

  <details class="settings-group">
    <summary class="settings-summary">文字樣式</summary>
    <div class="settings-body">
      <div class="field">
        <label class="field-label" for="settings-font">字型</label>
        <select id="settings-font" bind:value={settings.typography.fontFamily} class="select">
          {#each FONT_OPTIONS as font (font)}
            <option value={font}>{font}</option>
          {/each}
        </select>
      </div>
      <div class="grid-3">
        <label class="mini-field">標題級數（pt）<input bind:value={settings.typography.titleSize} class="input" type="number" min="8" max="48" step="0.5" /></label>
        <label class="mini-field">題目級數（pt）<input bind:value={settings.typography.bodySize} class="input" type="number" min="6" max="36" step="0.5" /></label>
        <label class="mini-field">選項級數（pt）<input bind:value={settings.typography.optionSize} class="input" type="number" min="6" max="36" step="0.5" /></label>
        <label class="mini-field">行距<input bind:value={settings.typography.lineSpacing} class="input" type="number" min="1" max="3" step="0.05" /></label>
        <label class="mini-field">段落間距（pt）<input bind:value={settings.typography.paragraphSpacing} class="input" type="number" min="0" max="40" step="0.5" /></label>
        <label class="mini-field">題目間距（pt）<input bind:value={settings.typography.questionSpacing} class="input" type="number" min="0" max="60" step="0.5" /></label>
      </div>
    </div>
  </details>

  <details class="settings-group">
    <summary class="settings-summary">題目配置</summary>
    <div class="settings-body">
      <div class="grid-2">
        <div class="field">
          <label class="field-label" for="settings-number-style">題號樣式</label>
          <select id="settings-number-style" bind:value={settings.layout.questionNumberStyle} class="select">
            <option value="arabic-dot">1. 2. 3.</option>
            <option value="arabic-paren">(1) (2) (3)</option>
            <option value="chinese-dot">一、二、三、</option>
          </select>
        </div>
        <div class="field">
          <label class="field-label" for="settings-option-label">選項標示</label>
          <select id="settings-option-label" bind:value={settings.layout.optionLabelStyle} class="select">
            <option value="alpha">A. B. C.</option>
            <option value="numeric">1. 2. 3.</option>
          </select>
        </div>
        <div class="field">
          <label class="field-label" for="settings-options-per-row">每行選項數</label>
          <select id="settings-options-per-row" bind:value={settings.layout.optionsPerRow} class="select">
            <option value={1}>1</option>
            <option value={2}>2</option>
            <option value={3}>3</option>
            <option value={4}>4</option>
          </select>
        </div>
        <div class="field">
          <label class="field-label" for="settings-section-heading">分段標題</label>
          <input id="settings-section-heading" bind:value={settings.layout.sectionHeading} class="input" placeholder="例如：第一部分：選擇題" />
        </div>
      </div>
      <div class="row checks">
        <label class="check"><input bind:checked={settings.layout.showPoints} type="checkbox" /> 顯示配分</label>
        <label class="check"><input bind:checked={settings.layout.showAnswers} type="checkbox" /> 附答案頁</label>
        <label class="check"><input bind:checked={settings.layout.indentOptions} type="checkbox" /> 選項縮排</label>
      </div>
    </div>
  </details>

  <details class="settings-group">
    <summary class="settings-summary">頁首／頁尾</summary>
    <div class="settings-body">
      <div class="field">
        <label class="check"><input bind:checked={settings.headerFooter.headerEnabled} type="checkbox" /> 顯示頁首</label>
        <input bind:value={settings.headerFooter.headerText} class="input" disabled={!settings.headerFooter.headerEnabled} placeholder="頁首文字" />
      </div>
      <div class="field">
        <label class="check"><input bind:checked={settings.headerFooter.footerEnabled} type="checkbox" /> 顯示頁尾</label>
        <input bind:value={settings.headerFooter.footerText} class="input" disabled={!settings.headerFooter.footerEnabled} placeholder="頁尾文字" />
      </div>
      <label class="check"><input bind:checked={settings.headerFooter.showPageNumber} type="checkbox" /> 顯示頁碼</label>
    </div>
  </details>
</div>

<style>
  .settings-panel {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .settings-group {
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--surface);
    overflow: hidden;
  }

  .settings-summary {
    padding: 9px 12px;
    font-size: 12.5px;
    font-weight: 650;
    color: var(--ink-2);
    cursor: pointer;
    user-select: none;
    background: var(--surface-2);
  }

  .settings-body {
    display: flex;
    flex-direction: column;
    gap: 10px;
    padding: 12px;
  }

  .grid-2 {
    display: grid;
    grid-template-columns: 1fr 1fr;
    gap: 8px;
  }

  .grid-3 {
    display: grid;
    grid-template-columns: repeat(3, 1fr);
    gap: 8px;
  }

  .grid-4 {
    display: grid;
    grid-template-columns: repeat(4, 1fr);
    gap: 6px;
  }

  .mini-field {
    display: flex;
    flex-direction: column;
    gap: 3px;
    font-size: 11.5px;
    color: var(--ink-3);
  }

  .mini-field .input {
    min-height: 28px;
    padding: 3px 7px;
  }

  .checks {
    gap: 14px;
    flex-wrap: wrap;
  }

  .check {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    font-size: 12.5px;
    cursor: pointer;
  }
</style>
