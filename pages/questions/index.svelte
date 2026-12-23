<script lang="ts">
  import { onMount } from 'svelte'
  import { SvelteSet } from 'svelte/reactivity'
  import AppIcon from '@/components/ui/AppIcon.svelte'
  import AppModal from '@/components/ui/AppModal.svelte'
  import MathRenderer from '@/components/math/MathRenderer.svelte'
  import { errorMessage, invoke } from '@/lib/api'
  import { confirm } from '@/stores/confirm.svelte'
  import { toast } from '@/stores/toast.svelte'
  import { router } from '@/router.svelte'
  import type { Question, QuestionListResult, QuestionType } from '@/shared/question'
  import { QUESTION_TYPE_LABELS, QUESTION_TYPES, answerToPlainText } from '@/shared/question'
  import type { Subject, Tag } from '@/shared/entities'

  let items = $state<Question[]>([])
  let total = $state(0)
  let offset = $state(0)
  const limit = 50
  let loading = $state(false)

  let searchInput = $state('')
  let debouncedSearch = $state('')
  let typeFilter = $state<QuestionType | null>(null)
  let tagFilter = $state<string | null>(null)
  let subjectFilter = $state<number | null>(null)

  let tags = $state<Tag[]>([])
  let subjects = $state<Subject[]>([])

  const selectedIds = new SvelteSet<number>()
  let detail = $state<Question | null>(null)
  let detailOpen = $state(false)

  const typeOptions = QUESTION_TYPES.map((value) => ({ value, label: QUESTION_TYPE_LABELS[value] }))

  const hasFilters = $derived(
    Boolean(debouncedSearch) || typeFilter !== null || tagFilter !== null || subjectFilter !== null,
  )

  const allPageSelected = $derived(
    items.length > 0 && items.every((question) => selectedIds.has(question.id)),
  )

  let searchTimer: ReturnType<typeof setTimeout> | null = null
  $effect(() => {
    const value = searchInput
    if (searchTimer) clearTimeout(searchTimer)
    searchTimer = setTimeout(() => {
      debouncedSearch = value
      offset = 0
      scheduleLoad()
    }, 250)
    return () => {
      if (searchTimer) clearTimeout(searchTimer)
    }
  })

  let filtersInitialized = false
  $effect(() => {
    void typeFilter
    void tagFilter
    void subjectFilter
    if (!filtersInitialized) {
      filtersInitialized = true
      return
    }
    offset = 0
    scheduleLoad()
  })

  let loadScheduled = false
  function scheduleLoad(): void {
    if (loadScheduled) return
    loadScheduled = true
    queueMicrotask(() => {
      loadScheduled = false
      void load()
    })
  }

  async function load(): Promise<void> {
    loading = true
    try {
      const result: QuestionListResult = await invoke('questions:list', {
        search: debouncedSearch || undefined,
        type: typeFilter,
        tag: tagFilter,
        subjectId: subjectFilter,
        offset,
        limit,
        sort: 'newest',
      })
      items = result.items
      total = result.total
    } catch (error) {
      toast.error('無法載入題庫', errorMessage(error))
    } finally {
      loading = false
    }
  }

  async function loadTaxonomy(): Promise<void> {
    try {
      const result = await invoke('taxonomy:list', undefined)
      tags = result.tags
      subjects = result.subjects
    } catch {
      // non-critical
    }
  }

  function changePage(direction: number): void {
    offset = Math.max(0, offset + direction * limit)
    void load()
  }

  function toggleSelected(id: number): void {
    if (selectedIds.has(id)) selectedIds.delete(id)
    else selectedIds.add(id)
  }

  function toggleSelectAll(): void {
    if (allPageSelected) {
      for (const question of items) selectedIds.delete(question.id)
    } else {
      for (const question of items) selectedIds.add(question.id)
    }
  }

  async function deleteOne(question: Question): Promise<void> {
    const confirmed = await confirm({
      title: '刪除題目',
      message: `確定要刪除題目 #${question.id} 嗎？此操作無法復原。`,
      confirmLabel: '刪除',
      danger: true,
    })
    if (!confirmed) return
    try {
      await invoke('questions:delete', { ids: [question.id] })
      selectedIds.delete(question.id)
      toast.success('題目已刪除')
      await load()
    } catch (error) {
      toast.error('刪除失敗', errorMessage(error))
    }
  }

  async function deleteSelected(): Promise<void> {
    const ids = [...selectedIds]
    const confirmed = await confirm({
      title: '批次刪除題目',
      message: `確定要刪除選取的 ${ids.length} 道題目嗎？此操作無法復原。`,
      confirmLabel: '刪除',
      danger: true,
    })
    if (!confirmed) return
    try {
      const result = await invoke('questions:delete', { ids })
      selectedIds.clear()
      toast.success(`已刪除 ${result.deleted} 道題目`)
      await load()
    } catch (error) {
      toast.error('刪除失敗', errorMessage(error))
    }
  }

  function openDetail(question: Question): void {
    detail = question
    detailOpen = true
  }

  function createExamFromSelection(): void {
    const ids = [...selectedIds]
    void router.navigate('/exams/new', { ids: ids.join(',') })
  }

  function addDetailToExam(): void {
    if (!detail) return
    void router.navigate('/exams/new', { ids: String(detail.id) })
  }

  function typeLabel(type: QuestionType): string {
    return QUESTION_TYPE_LABELS[type]
  }

  function typeBadgeClass(type: QuestionType): string {
    switch (type) {
      case 'multiple_choice':
        return 'badge-accent'
      case 'true_false':
        return 'badge-warning'
      case 'fill_blank':
        return 'badge-success'
      default:
        return ''
    }
  }

  function answerText(question: Question): string {
    if (question.answer.kind === 'choice') {
      return question.answer.optionIds
        .map((id) => {
          const index = question.options.findIndex((option) => option.id === id)
          return index >= 0 ? String.fromCharCode(65 + index) : '?'
        })
        .join(', ')
    }
    return answerToPlainText(question.answer)
  }

  function formatDate(iso: string): string {
    try {
      return new Date(iso).toLocaleDateString('zh-TW', { year: 'numeric', month: '2-digit', day: '2-digit' })
    } catch {
      return iso
    }
  }

  onMount(() => {
    void Promise.all([load(), loadTaxonomy()])
  })
</script>

<div class="page">
  <header class="page-header">
    <div>
      <h1 class="page-title">題庫</h1>
      <div class="page-subtitle">{total} 道題目</div>
    </div>
    <div class="row">
      <button class="btn btn-primary" onclick={() => void router.navigate('/questions/new')}>
        <AppIcon name="plus" size={14} /> 新增題目
      </button>
    </div>
  </header>

  <div class="page-scroll">
    <div class="filters card">
      <div class="search-wrap">
        <AppIcon name="search" size={14} />
        <input bind:value={searchInput} class="search-input" placeholder="搜尋題目內容、選項、標籤或 LaTeX…" aria-label="搜尋題目" />
        {#if searchInput}
          <button class="clear-search" aria-label="清除搜尋" onclick={() => (searchInput = '')}>
            <AppIcon name="x" size={12} />
          </button>
        {/if}
      </div>
      <select bind:value={typeFilter} class="select filter-select" aria-label="題型篩選">
        <option value={null}>全部題型</option>
        {#each typeOptions as option (option.value)}
          <option value={option.value}>{option.label}</option>
        {/each}
      </select>
      <select bind:value={tagFilter} class="select filter-select" aria-label="標籤篩選">
        <option value={null}>全部標籤</option>
        {#each tags as tag (tag.id)}
          <option value={tag.name}>{tag.name}</option>
        {/each}
      </select>
      <select bind:value={subjectFilter} class="select filter-select" aria-label="科目篩選">
        <option value={null}>全部科目</option>
        {#each subjects as subject (subject.id)}
          <option value={subject.id}>{subject.name}</option>
        {/each}
      </select>
    </div>

    {#if selectedIds.size > 0}
      <div class="selection-bar card">
        <span>已選取 {selectedIds.size} 道題目</span>
        <button class="btn btn-sm" onclick={createExamFromSelection}>
          <AppIcon name="exam" size={12} /> 建立考卷
        </button>
        <button class="btn btn-sm btn-danger" onclick={() => void deleteSelected()}>
          <AppIcon name="trash" size={12} /> 刪除
        </button>
        <button class="btn btn-sm btn-ghost" onclick={() => selectedIds.clear()}>清除選取</button>
      </div>
    {/if}

    {#if loading}
      <div class="card empty-state">載入題目中…</div>
    {:else if items.length === 0}
      <div class="card empty-state">
        <div class="empty-state-title">{hasFilters ? '沒有符合條件的題目' : '題庫還是空的'}</div>
        {#if hasFilters}
          <div>請嘗試調整搜尋關鍵字或篩選條件。</div>
        {:else}
          <div>點擊右上角「新增題目」開始建立題庫。</div>
        {/if}
      </div>
    {:else}
      <div class="question-list card">
        <div class="list-head">
          <label class="row select-all">
            <input type="checkbox" checked={allPageSelected} onchange={toggleSelectAll} />
            全選本頁
          </label>
          <span class="muted">第 {offset + 1}–{Math.min(offset + limit, total)} 筆，共 {total} 筆</span>
        </div>

        {#each items as question (question.id)}
          <div
            class="question-row {selectedIds.has(question.id) ? 'question-row-selected' : ''}"
            role="button"
            tabindex="0"
            onclick={() => openDetail(question)}
            onkeydown={(event) => {
              if (event.key === 'Enter' || event.key === ' ') {
                event.preventDefault()
                openDetail(question)
              }
            }}
          >
            <input
              type="checkbox"
              class="row-checkbox"
              checked={selectedIds.has(question.id)}
              aria-label={`選取題目 ${question.id}`}
              onclick={(event) => event.stopPropagation()}
              onchange={() => toggleSelected(question.id)}
            />
            <span class="badge {typeBadgeClass(question.type)}">{typeLabel(question.type)}</span>
            <div class="question-stem">
              <MathRenderer content={question.stem} />
              {#if question.options.length}
                <div class="option-preview">
                  {#each question.options.slice(0, 4) as option, index (option.id)}
                    <span class="option-chip">
                      {String.fromCharCode(65 + index)}. <MathRenderer content={option.content} />
                    </span>
                  {/each}
                </div>
              {/if}
            </div>
            <div class="question-tags">
              {#each question.tags.slice(0, 3) as tag (tag)}
                <span class="badge badge-accent">{tag}</span>
              {/each}
              {#if question.tags.length > 3}
                <span class="badge">+{question.tags.length - 3}</span>
              {/if}
            </div>
            <span class="question-date">{formatDate(question.createdAt)}</span>
            <div class="row-actions">
              <button
                class="btn btn-sm btn-ghost"
                title="編輯"
                onclick={(event) => {
                  event.stopPropagation()
                  void router.navigate(`/questions/${question.id}`)
                }}
              >
                <AppIcon name="edit" size={12} />
              </button>
              <button
                class="btn btn-sm btn-ghost row-delete"
                title="刪除"
                onclick={(event) => {
                  event.stopPropagation()
                  void deleteOne(question)
                }}
              >
                <AppIcon name="trash" size={12} />
              </button>
            </div>
          </div>
        {/each}

        {#if total > limit}
          <div class="pagination">
            <button class="btn btn-sm" disabled={offset === 0} onclick={() => changePage(-1)}>上一頁</button>
            <span class="muted">第 {Math.floor(offset / limit) + 1} / {Math.ceil(total / limit)} 頁</span>
            <button class="btn btn-sm" disabled={offset + limit >= total} onclick={() => changePage(1)}>下一頁</button>
          </div>
        {/if}
      </div>
    {/if}
  </div>

  <AppModal open={detailOpen} title={detail ? `題目 #${detail.id}` : '題目'} size="lg" onClose={() => (detailOpen = false)}>
    {#if detail}
      <div class="detail-body">
        <div class="row detail-meta">
          <span class="badge {typeBadgeClass(detail.type)}">{typeLabel(detail.type)}</span>
          {#each detail.tags as tag (tag)}
            <span class="badge badge-accent">{tag}</span>
          {/each}
          <span class="spacer"></span>
          <span class="muted">{formatDate(detail.createdAt)}</span>
        </div>

        <div class="detail-section">
          <div class="field-label">題幹</div>
          <MathRenderer content={detail.stem} />
        </div>

        {#if detail.options.length}
          <div class="detail-section">
            <div class="field-label">選項</div>
            {#each detail.options as option, index (option.id)}
              <div class="detail-option">
                <span class="detail-option-label">{String.fromCharCode(65 + index)}.</span>
                <MathRenderer content={option.content} />
                {#if detail.answer.kind === 'choice' && detail.answer.optionIds.includes(option.id)}
                  <AppIcon name="check" size={13} class="answer-check" />
                {/if}
              </div>
            {/each}
          </div>
        {/if}

        <div class="detail-section">
          <div class="field-label">答案</div>
          <div>{answerText(detail)}</div>
        </div>

        {#if detail.explanation}
          <div class="detail-section">
            <div class="field-label">解析</div>
            <MathRenderer content={detail.explanation} />
          </div>
        {/if}
      </div>
    {/if}
    {#snippet footer()}
      <button class="btn" onclick={() => (detailOpen = false)}>關閉</button>
      {#if detail}
        <button class="btn" onclick={() => void router.navigate(`/questions/${detail?.id ?? ''}`)}>編輯</button>
        <button class="btn btn-primary" onclick={addDetailToExam}>加入考卷</button>
      {/if}
    {/snippet}
  </AppModal>
</div>

<style>
  .filters {
    display: flex;
    gap: 8px;
    align-items: center;
    padding: 10px;
    margin-bottom: 12px;
    flex-wrap: wrap;
  }

  .search-wrap {
    display: flex;
    align-items: center;
    gap: 7px;
    flex: 1;
    min-width: 220px;
    height: 32px;
    padding: 0 10px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    background: var(--surface);
    color: var(--ink-3);
  }

  .search-wrap:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }

  .search-input {
    flex: 1;
    border: none;
    outline: none;
    background: transparent;
    font-size: 13px;
    font-family: inherit;
  }

  .clear-search {
    border: none;
    background: transparent;
    color: var(--ink-3);
    cursor: pointer;
    display: inline-flex;
  }

  .filter-select {
    width: auto;
    min-width: 130px;
  }

  .selection-bar {
    display: flex;
    align-items: center;
    gap: 8px;
    padding: 8px 12px;
    margin-bottom: 12px;
    font-size: 13px;
    border-color: var(--accent);
    background: var(--accent-soft);
  }

  .question-list {
    overflow: hidden;
    margin-bottom: 24px;
  }

  .list-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 8px 14px;
    border-bottom: 1px solid var(--line);
    background: var(--surface-2);
    font-size: 12px;
  }

  .select-all {
    gap: 6px;
    font-size: 12px;
    cursor: pointer;
  }

  .question-row {
    display: flex;
    align-items: center;
    gap: 12px;
    padding: 10px 14px;
    border-bottom: 1px solid var(--line);
    cursor: pointer;
    content-visibility: auto;
    contain-intrinsic-size: auto 64px;
  }

  .question-row:last-of-type {
    border-bottom: none;
  }

  .question-row:hover {
    background: var(--surface-2);
  }

  .question-row-selected {
    background: var(--accent-soft);
  }

  .row-checkbox {
    margin: 0;
  }

  .question-stem {
    flex: 1;
    min-width: 0;
    font-size: 13px;
    display: -webkit-box;
    -webkit-line-clamp: 2;
    line-clamp: 2;
    -webkit-box-orient: vertical;
    overflow: hidden;
  }

  .option-preview {
    display: flex;
    gap: 10px;
    flex-wrap: wrap;
    margin-top: 3px;
    color: var(--ink-2);
    font-size: 12px;
  }

  .option-chip {
    display: inline-flex;
    gap: 3px;
    align-items: center;
    max-width: 220px;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .question-tags {
    display: flex;
    gap: 4px;
    max-width: 220px;
    flex-wrap: wrap;
    justify-content: flex-end;
  }

  .question-date {
    font-size: 11.5px;
    color: var(--ink-3);
    min-width: 82px;
    text-align: right;
  }

  .row-actions {
    display: flex;
    gap: 2px;
  }

  .row-delete:hover {
    color: var(--danger);
    background: var(--danger-soft);
  }

  .pagination {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 12px;
    padding: 10px;
    border-top: 1px solid var(--line);
  }

  .detail-body {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .detail-meta {
    flex-wrap: wrap;
  }

  .detail-section {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .detail-option {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 2px 0;
  }

  .detail-option-label {
    font-weight: 650;
    font-size: 12.5px;
  }

  .answer-check {
    color: var(--success);
  }

  @media (max-width: 1200px) {
    .question-date {
      display: none;
    }
  }
</style>
