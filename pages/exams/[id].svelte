<script lang="ts">
  import { onDestroy, onMount, tick } from 'svelte'
  import { SvelteSet } from 'svelte/reactivity'
  import AppIcon from '@/components/ui/AppIcon.svelte'
  import AppModal from '@/components/ui/AppModal.svelte'
  import ExamItemEditor from '@/components/exam/ExamItemEditor.svelte'
  import ExamPaperPreview from '@/components/exam/ExamPaperPreview.svelte'
  import ExamSettingsPanel from '@/components/exam/ExamSettingsPanel.svelte'
  import MathRenderer from '@/components/math/MathRenderer.svelte'
  import { errorMessage, invoke, tryInvoke } from '@/lib/api'
  import { confirm } from '@/stores/confirm.svelte'
  import { toast } from '@/stores/toast.svelte'
  import { router } from '@/router.svelte'
  import type { Exam, ExamItemSnapshot, ExamSettings } from '@/shared/exam'
  import { createDefaultExamSettings } from '@/shared/defaults'
  import type { ExamTemplate } from '@/shared/exam'
  import type { Question, QuestionType } from '@/shared/question'
  import { QUESTION_TYPE_LABELS } from '@/shared/question'
  import { exportExamDocx } from '@/lib/docx-export'

  interface EditorItem {
    key: string
    questionId: number | null
    points: number | null
    snapshot: ExamItemSnapshot
  }

  let exam = $state<Exam | null>(null)
  let loading = $state(true)
  let saving = $state(false)
  let title = $state('')
  let settings = $state<ExamSettings>(createDefaultExamSettings())
  let items = $state<EditorItem[]>([])
  let selectedTemplateId = $state<number | null>(null)
  let templates = $state<ExamTemplate[]>([])
  let tab = $state<'edit' | 'preview'>('edit')
  let pageBreaks = $state<number[]>([])
  let savedSnapshot = $state('')

  let pickerOpen = $state(false)
  let pickerSearch = $state('')
  let pickerResults = $state<Question[]>([])
  const pickerSelected = new SvelteSet<number>()
  let pickerLoading = $state(false)
  let editingIndex = $state<number | null>(null)
  const editingItem = $derived(editingIndex === null ? null : (items[editingIndex] ?? null))

  const examId = $derived(Number(router.params.id))

  function serialize(): string {
    return JSON.stringify({
      title,
      settings,
      templateId: selectedTemplateId,
      items: items.map((item) => ({ questionId: item.questionId, points: item.points ?? null, snapshot: item.snapshot })),
    })
  }

  const dirty = $derived(savedSnapshot !== '' && serialize() !== savedSnapshot)

  const previewExam = $derived<Exam>({
    id: exam?.id ?? 0,
    title,
    templateId: selectedTemplateId,
    settings,
    items: items.map((item, index) => ({
      id: index + 1,
      examId: exam?.id ?? 0,
      orderIndex: index,
      questionId: item.questionId,
      points: item.points ?? null,
      snapshot: item.snapshot,
    })),
    createdAt: exam?.createdAt ?? '',
    updatedAt: exam?.updatedAt ?? '',
  })

  function typeLabel(type: QuestionType): string {
    return QUESTION_TYPE_LABELS[type]
  }

  function toEditorItems(source: Exam): EditorItem[] {
    return source.items.map((item) => ({
      key: crypto.randomUUID(),
      questionId: item.questionId,
      points: item.points,
      snapshot: structuredClone(item.snapshot),
    }))
  }

  async function load(): Promise<void> {
    loading = true
    try {
      const result = await invoke('exams:get', { id: examId })
      exam = result
      if (result) {
        title = result.title
        settings = result.settings
        selectedTemplateId = result.templateId
        items = toEditorItems(result)
        savedSnapshot = serialize()
      }
      templates = (await tryInvoke('templates:list', undefined)) ?? []
    } catch (error) {
      toast.error('無法載入考卷', errorMessage(error))
    } finally {
      loading = false
    }
  }

  async function save(): Promise<void> {
    if (!exam) return
    saving = true
    title = title.trim() || '未命名考卷'
    try {
      const data = JSON.parse(serialize())
      await invoke('exams:update', { id: exam.id, data })
      savedSnapshot = serialize()
      toast.success('考卷已儲存')
    } catch (error) {
      toast.error('儲存失敗', errorMessage(error))
    } finally {
      saving = false
    }
  }

  async function applyTemplate(): Promise<void> {
    const template = templates.find((entry) => entry.id === selectedTemplateId)
    if (!template) return
    if (dirty) {
      const confirmed = await confirm({
        title: '套用範本',
        message: '目前的修改尚未儲存，套用範本會覆蓋排版設定。要繼續嗎？',
        confirmLabel: '套用',
      })
      if (!confirmed) return
    }
    settings = JSON.parse(JSON.stringify(template.settings)) as ExamSettings
  }

  function resetSettings(): void {
    settings = createDefaultExamSettings()
  }

  function moveItem(index: number, delta: number): void {
    const target = index + delta
    const current = items[index]
    const other = items[target]
    if (!current || !other) return
    items[index] = other
    items[target] = current
  }

  function removeItem(index: number): void {
    items = items.filter((_, position) => position !== index)
  }

  function shuffleArray<T>(array: T[]): T[] {
    const result = [...array]
    for (let i = result.length - 1; i > 0; i -= 1) {
      const j = Math.floor(Math.random() * (i + 1))
      const current = result[i] as T
      result[i] = result[j] as T
      result[j] = current
    }
    return result
  }

  function shuffleItems(): void {
    items = shuffleArray(items)
  }

  function shuffleOptions(index: number): void {
    const item = items[index]
    if (!item) return
    item.snapshot = { ...item.snapshot, options: shuffleArray(item.snapshot.options) }
  }

  function saveItemEdit(snapshot: ExamItemSnapshot): void {
    const index = editingIndex
    if (index === null) return
    const item = items[index]
    if (item) item.snapshot = snapshot
  }

  let pickerTimer: ReturnType<typeof setTimeout> | null = null

  function debouncedPickerLoad(): void {
    if (pickerTimer) clearTimeout(pickerTimer)
    pickerTimer = setTimeout(() => void loadPicker(), 250)
  }

  async function loadPicker(): Promise<void> {
    pickerLoading = true
    try {
      const result = await invoke('questions:list', {
        search: pickerSearch || undefined,
        limit: 60,
        sort: 'newest',
      })
      pickerResults = await Promise.all(
        result.items.map(async (question) => {
          try {
            return (await invoke('questions:get', { id: question.id })) ?? question
          } catch {
            return question
          }
        }),
      )
    } catch (error) {
      toast.error('無法搜尋題庫', errorMessage(error))
    } finally {
      pickerLoading = false
    }
  }

  function openPicker(): void {
    pickerOpen = true
    pickerSelected.clear()
    void loadPicker()
  }

  function togglePicker(id: number): void {
    if (pickerSelected.has(id)) pickerSelected.delete(id)
    else pickerSelected.add(id)
  }

  async function addPickedQuestions(): Promise<void> {
    const ids = [...pickerSelected]
    try {
      for (const id of ids) {
        const question = await invoke('questions:get', { id })
        if (!question) continue
        items = [
          ...items,
          {
            key: crypto.randomUUID(),
            questionId: question.id,
            points: null,
            snapshot: {
              stem: question.stem,
              type: question.type,
              options: question.options,
              answer: question.answer,
            },
          },
        ]
      }
      pickerOpen = false
      toast.success(`已加入 ${ids.length} 道題目`)
    } catch (error) {
      toast.error('加入題目失敗', errorMessage(error))
    }
  }

  async function exportDocx(): Promise<void> {
    try {
      if (tab !== 'preview') {
        tab = 'preview'
        await tick()
        await new Promise((resolve) => setTimeout(resolve, 800))
      }
      // Nested settings and computed values are state proxies; clone to plain data.
      const exportExam = JSON.parse(JSON.stringify(previewExam)) as Exam
      const saved = await exportExamDocx(exportExam, [...pageBreaks])
      if (saved) toast.success('考卷已匯出為 DOCX')
    } catch (error) {
      toast.error('匯出失敗', errorMessage(error))
    }
  }

  const removeLeaveGuard = router.onLeave(async () => {
    if (!dirty) return true
    return await confirm({
      title: '放棄未儲存的變更？',
      message: '這份考卷還有尚未儲存的變更。要放棄變更並離開嗎？',
      confirmLabel: '放棄變更',
      danger: true,
    })
  })

  onDestroy(removeLeaveGuard)

  onMount(() => {
    void load()
  })
</script>

<div class="page">
  <header class="page-header exam-header">
    <button class="btn btn-ghost" title="回到考卷列表" onclick={() => void router.navigate('/exams')}>
      <AppIcon name="arrow-left" size={14} />
    </button>
    <input bind:value={title} class="title-input" aria-label="考卷標題" />
    {#if dirty}
      <span class="badge badge-warning">未儲存</span>
    {/if}
    <div class="spacer"></div>
    <select bind:value={selectedTemplateId} class="select template-select" aria-label="套用範本">
      <option value={null}>不套用範本</option>
      {#each templates as template (template.id)}
        <option value={template.id}>{template.name}</option>
      {/each}
    </select>
    <button class="btn" disabled={selectedTemplateId === null} onclick={() => void applyTemplate()}>套用範本</button>
    <button class="btn btn-primary" disabled={saving} onclick={() => void save()}>
      <AppIcon name="save" size={13} /> {saving ? '儲存中…' : '儲存'}
    </button>
  </header>

  <div class="tab-bar">
    <button class="tab {tab === 'edit' ? 'tab-active' : ''}" onclick={() => (tab = 'edit')}>編輯題目與排版</button>
    <button class="tab {tab === 'preview' ? 'tab-active' : ''}" onclick={() => (tab = 'preview')}>預覽與匯出</button>
  </div>

  {#if loading}
    <div class="page-scroll">
      <div class="card empty-state">載入考卷中…</div>
    </div>
  {:else if !exam}
    <div class="page-scroll">
      <div class="card empty-state">
        <div class="empty-state-title">找不到這份考卷</div>
        <button class="btn" onclick={() => void router.navigate('/exams')}>回到考卷列表</button>
      </div>
    </div>
  {:else}
    <div class="editor-body">
      {#if tab === 'edit'}
        <div class="edit-layout">
          <section class="items-pane">
            <div class="items-toolbar">
              <button class="btn" onclick={openPicker}>
                <AppIcon name="plus" size={13} /> 從題庫新增題目
              </button>
              <button class="btn" disabled={items.length < 2} onclick={shuffleItems}>
                <AppIcon name="shuffle" size={13} /> 隨機排序
              </button>
              <div class="spacer"></div>
              <span class="muted">{items.length} 題</span>
            </div>

            {#if items.length === 0}
              <div class="card empty-state">
                <div class="empty-state-title">考卷還沒有題目</div>
                <div>點擊「從題庫新增題目」開始組合考卷。</div>
              </div>
            {:else}
              <div class="item-list">
                {#each items as item, index (item.key)}
                  <div class="card item-card">
                    <div class="item-head">
                      <span class="item-number">{index + 1}</span>
                      <span class="badge">{typeLabel(item.snapshot.type)}</span>
                      <label class="points-field">
                        配分
                        <input bind:value={item.points} class="input points-input" type="number" min="0" step="0.5" placeholder="–" />
                      </label>
                      <div class="spacer"></div>
                      <button class="btn btn-sm btn-ghost" title="上移" disabled={index === 0} onclick={() => moveItem(index, -1)}>
                        <AppIcon name="arrow-up" size={12} />
                      </button>
                      <button class="btn btn-sm btn-ghost" title="下移" disabled={index === items.length - 1} onclick={() => moveItem(index, 1)}>
                        <AppIcon name="arrow-down" size={12} />
                      </button>
                      <button class="btn btn-sm btn-ghost" title="打亂選項" onclick={() => shuffleOptions(index)}>
                        <AppIcon name="shuffle" size={12} />
                      </button>
                      <button class="btn btn-sm btn-ghost" title="編輯內容" onclick={() => (editingIndex = index)}>
                        <AppIcon name="edit" size={12} />
                      </button>
                      <button class="btn btn-sm btn-ghost item-remove" title="移除" onclick={() => removeItem(index)}>
                        <AppIcon name="trash" size={12} />
                      </button>
                    </div>
                    <div class="item-stem">
                      <MathRenderer content={item.snapshot.stem} />
                    </div>
                    {#if item.snapshot.options.length}
                      <div class="item-options">
                        {#each item.snapshot.options as option, optIndex (option.id)}
                          <span class="item-option">
                            <span class="item-option-label">{String.fromCharCode(65 + optIndex)}.</span>
                            <MathRenderer content={option.content} inline />
                          </span>
                        {/each}
                      </div>
                    {/if}
                  </div>
                {/each}
              </div>
            {/if}
          </section>

          <aside class="settings-pane">
            <div class="settings-head">
              <span class="field-label">排版設定</span>
              <button class="btn btn-sm btn-ghost" onclick={resetSettings}>重設</button>
            </div>
            <ExamSettingsPanel bind:settings />
          </aside>
        </div>
      {:else}
        <div class="preview-layout">
          <div class="preview-toolbar">
            <span class="muted">版面分頁與匯出的 DOCX 使用相同的頁面尺寸、邊界與字級設定。</span>
            <div class="spacer"></div>
            <button class="btn btn-primary" onclick={() => void exportDocx()}>
              <AppIcon name="download" size={13} /> 匯出 DOCX
            </button>
          </div>
          <div class="preview-pane">
            <ExamPaperPreview exam={previewExam} onPageBreaks={(breaks) => (pageBreaks = breaks)} />
          </div>
        </div>
      {/if}
    </div>
  {/if}

  <AppModal open={pickerOpen} title="從題庫加入題目" size="lg" onClose={() => (pickerOpen = false)}>
    <div class="picker">
      <input bind:value={pickerSearch} class="input" placeholder="搜尋題目…" aria-label="搜尋題目" oninput={debouncedPickerLoad} />
      {#if pickerLoading}
        <div class="empty-state">搜尋中…</div>
      {:else if pickerResults.length === 0}
        <div class="empty-state">沒有找到題目</div>
      {:else}
        <div class="picker-list">
          {#each pickerResults as question (question.id)}
            <label class="picker-row">
              <input type="checkbox" checked={pickerSelected.has(question.id)} onchange={() => togglePicker(question.id)} />
              <div class="picker-content">
                <div class="picker-heading">
                  <span class="badge">{typeLabel(question.type)}</span>
                  {#each question.tags.slice(0, 2) as tag (tag)}
                    <span class="badge badge-accent">{tag}</span>
                  {/each}
                </div>
                <div class="picker-stem"><MathRenderer content={question.stem} /></div>
                {#if question.options.length}
                  <div class="picker-options">
                    {#each question.options as option, optIndex (option.id)}
                      <span class="picker-option">
                        <span class="item-option-label">{String.fromCharCode(65 + optIndex)}.</span>
                        <MathRenderer content={option.content} inline />
                      </span>
                    {/each}
                  </div>
                {/if}
              </div>
            </label>
          {/each}
        </div>
      {/if}
    </div>
    {#snippet footer()}
      <button class="btn" onclick={() => (pickerOpen = false)}>取消</button>
      <button class="btn btn-primary" disabled={pickerSelected.size === 0} onclick={() => void addPickedQuestions()}>
        加入 {pickerSelected.size} 題
      </button>
    {/snippet}
  </AppModal>

  {#if editingItem}
    {#key editingItem.key}
      <ExamItemEditor
        open
        snapshot={editingItem.snapshot}
        onClose={() => (editingIndex = null)}
        onSave={saveItemEdit}
      />
    {/key}
  {/if}
</div>

<style>
  .exam-header {
    gap: 10px;
  }

  .title-input {
    min-width: 200px;
    max-width: 360px;
    height: 32px;
    padding: 4px 10px;
    border: 1px solid transparent;
    border-radius: var(--radius-sm);
    background: transparent;
    font-size: 16px;
    font-weight: 650;
    color: var(--ink);
  }

  .title-input:hover,
  .title-input:focus {
    border-color: var(--line-strong);
    background: var(--surface);
    outline: none;
  }

  .template-select {
    width: 170px;
  }

  .tab-bar {
    display: flex;
    gap: 2px;
    padding: 6px 28px 0;
    border-bottom: 1px solid var(--line);
    background: var(--bg);
  }

  .tab {
    height: 30px;
    padding: 0 14px;
    border: none;
    border-bottom: 2px solid transparent;
    background: transparent;
    font-size: 13px;
    color: var(--ink-2);
    cursor: pointer;
  }

  .tab-active {
    color: var(--accent-strong);
    border-bottom-color: var(--accent);
    font-weight: 600;
  }

  .editor-body {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
    overflow: hidden;
  }

  .edit-layout {
    flex: 1;
    min-height: 0;
    display: flex;
  }

  .items-pane {
    flex: 1;
    min-width: 0;
    overflow-y: auto;
    padding: 14px 20px 28px;
  }

  .settings-pane {
    width: 344px;
    min-width: 344px;
    overflow-y: auto;
    border-left: 1px solid var(--line);
    background: var(--surface-2);
    padding: 12px;
  }

  .settings-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: 8px;
  }

  .items-toolbar {
    display: flex;
    align-items: center;
    gap: 8px;
    margin-bottom: 12px;
  }

  .item-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .item-card {
    padding: 10px 12px;
  }

  .item-head {
    display: flex;
    align-items: center;
    gap: 6px;
  }

  .item-number {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    min-width: 22px;
    height: 22px;
    padding: 0 5px;
    border-radius: 5px;
    background: var(--ink);
    color: var(--bg);
    font-size: 11.5px;
    font-weight: 700;
  }

  .points-field {
    display: inline-flex;
    align-items: center;
    gap: 5px;
    margin-left: 6px;
    font-size: 11.5px;
    color: var(--ink-3);
  }

  .points-input {
    width: 62px;
    min-height: 24px;
    height: 24px;
    padding: 1px 6px;
    font-size: 12px;
  }

  .item-stem {
    margin-top: 6px;
    font-size: 13px;
  }

  .item-options {
    display: flex;
    flex-wrap: wrap;
    gap: 8px 16px;
    margin-top: 4px;
    font-size: 12px;
    color: var(--ink-2);
  }

  .item-option {
    display: inline-flex;
    align-items: flex-start;
    gap: 3px;
    min-width: 0;
    max-width: 100%;
  }

  .item-option-label {
    flex-shrink: 0;
  }

  .item-remove:hover {
    color: var(--danger);
    background: var(--danger-soft);
  }

  .preview-layout {
    flex: 1;
    min-height: 0;
    display: flex;
    flex-direction: column;
  }

  .preview-toolbar {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 20px;
    border-bottom: 1px solid var(--line);
    font-size: 12px;
  }

  .preview-pane {
    flex: 1;
    min-height: 0;
    display: flex;
    background: var(--surface-3);
  }

  .preview-pane > :global(*) {
    flex: 1;
  }

  .picker {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .picker-list {
    display: flex;
    flex-direction: column;
    max-height: 46vh;
    overflow-y: auto;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
  }

  .picker-row {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    padding: 7px 10px;
    border-bottom: 1px solid var(--line);
    cursor: pointer;
    font-size: 12.5px;
  }

  .picker-row:last-child {
    border-bottom: none;
  }

  .picker-row:hover {
    background: var(--surface-2);
  }

  .picker-content {
    flex: 1;
    min-width: 0;
  }

  .picker-heading {
    display: flex;
    align-items: center;
    gap: 5px;
    margin-bottom: 4px;
  }

  .picker-stem {
    min-width: 0;
    overflow: visible;
    white-space: normal;
  }

  .picker-options {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 3px 12px;
    margin-top: 5px;
    color: var(--ink-2);
  }

  .picker-option {
    display: flex;
    align-items: flex-start;
    gap: 3px;
    min-width: 0;
    overflow-wrap: anywhere;
  }

  :global(.ML__keyboard) {
    position: fixed !important;
    z-index: 2147483647 !important;
  }
</style>
