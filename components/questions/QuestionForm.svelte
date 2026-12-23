<script lang="ts">
  import { onDestroy, onMount, untrack } from 'svelte'
  import AppIcon from '@/components/ui/AppIcon.svelte'
  import AppModal from '@/components/ui/AppModal.svelte'
  import ContentEditor from '@/components/content/ContentEditor.svelte'
  import OcrWorkspace from '@/components/ocr/OcrWorkspace.svelte'
  import TagInput from '@/components/questions/TagInput.svelte'
  import { errorMessage, invoke } from '@/lib/api'
  import { confirm } from '@/stores/confirm.svelte'
  import { toast } from '@/stores/toast.svelte'
  import type { Question, QuestionAnswer, QuestionOption, QuestionType } from '@/shared/question'
  import { QUESTION_TYPE_LABELS } from '@/shared/question'
  import type { RichContent } from '@/shared/content'
  import { emptyContent, isEmptyContent, normalizeLatex } from '@/shared/content'
  import type { Subject, Tag } from '@/shared/entities'
  import { router } from '@/router.svelte'

  let {
    question = null,
    initialStem = null,
    onSaved,
  }: {
    question?: Question | null
    initialStem?: RichContent | null
    onSaved?: (question: Question, action: 'return' | 'next') => void
  } = $props()

  // Fields are seeded once from the props; the form owns them afterwards.
  const seed = untrack(() => ({ question, initialStem }))

  const isEdit = $derived(Boolean(question?.id))

  function makeOption(): QuestionOption {
    return { id: crypto.randomUUID(), content: emptyContent() }
  }

  let type = $state<QuestionType>(seed.question?.type ?? 'multiple_choice')
  let stem = $state<RichContent>(seed.question?.stem ?? seed.initialStem ?? emptyContent())
  let options = $state<QuestionOption[]>(
    seed.question?.options.length
      ? seed.question.options.map((option) => ({ ...option }))
      : [makeOption(), makeOption(), makeOption(), makeOption()],
  )
  let answerOptionIds = $state<string[]>(seed.question?.answer.kind === 'choice' ? [...seed.question.answer.optionIds] : [])
  let booleanAnswer = $state<'O' | 'X'>(seed.question?.answer.kind === 'boolean' ? seed.question.answer.value : 'O')
  let textAnswer = $state<string>(seed.question?.answer.kind === 'text' ? seed.question.answer.value : '')
  let tags = $state<string[]>(seed.question?.tags ?? [])
  let subjectId = $state<number | null>(seed.question?.subjectId ?? null)
  let explanation = $state<RichContent>(seed.question?.explanation ?? emptyContent())

  let taxonomy = $state<{ subjects: Subject[]; tags: Tag[] }>({ subjects: [], tags: [] })
  let saving = $state(false)
  let ocrOpen = $state(false)
  let attempted = $state(false)

  function buildAnswer(): QuestionAnswer {
    switch (type) {
      case 'multiple_choice':
        return { kind: 'choice', optionIds: answerOptionIds }
      case 'true_false':
        return { kind: 'boolean', value: booleanAnswer }
      default:
        return { kind: 'text', value: textAnswer }
    }
  }

  function formSnapshot(): string {
    return JSON.stringify({
      type,
      stem,
      options,
      answer: buildAnswer(),
      explanation,
      tags,
      subjectId,
    })
  }

  let baseline = $state(formSnapshot())
  const dirty = $derived(baseline !== formSnapshot())

  const typeOptions = (Object.keys(QUESTION_TYPE_LABELS) as QuestionType[]).map((value) => ({
    value,
    label: QUESTION_TYPE_LABELS[value],
  }))

  function optionLabel(index: number): string {
    return String.fromCharCode(65 + index)
  }

  function changeType(next: QuestionType): void {
    type = next
    if (next === 'multiple_choice' && options.length < 2) {
      options = [makeOption(), makeOption()]
    }
  }

  function addOption(): void {
    options = [...options, makeOption()]
  }

  function removeOption(index: number): void {
    const removed = options[index]
    options = options.filter((_, position) => position !== index)
    if (removed) answerOptionIds = answerOptionIds.filter((id) => id !== removed.id)
  }

  function toggleAnswer(optionId: string): void {
    answerOptionIds = answerOptionIds.includes(optionId)
      ? answerOptionIds.filter((id) => id !== optionId)
      : [...answerOptionIds, optionId]
  }

  function insertFromOcr(latex: string): void {
    stem = {
      version: 1,
      blocks: [...stem.blocks, { type: 'display_math', latex: normalizeLatex(latex) }],
    }
    ocrOpen = false
    toast.success('已將辨識結果插入題幹，請確認內容正確')
  }

  const validationErrors = $derived.by(() => {
    if (!attempted) return []
    const errors: string[] = []
    if (isEmptyContent(stem)) errors.push('請輸入題幹內容')
    if (type === 'multiple_choice') {
      const filled = options.filter((option) => !isEmptyContent(option.content))
      if (filled.length < 2) errors.push('選擇題至少需要兩個選項')
      if (answerOptionIds.length === 0) errors.push('請勾選正確答案')
    }
    if ((type === 'fill_blank' || type === 'short_answer') && !textAnswer.trim()) {
      errors.push('請輸入參考答案')
    }
    return errors
  })

  async function save(action: 'return' | 'next' = 'return'): Promise<void> {
    if (saving) return
    attempted = true
    if (validationErrors.length > 0) {
      toast.warning('請先修正表單中的問題')
      return
    }
    saving = true
    try {
      const payload = {
        type,
        stem,
        options: type === 'multiple_choice' ? options : [],
        answer: buildAnswer(),
        explanation: isEmptyContent(explanation) ? null : explanation,
        tags,
        subjectId,
      }
      // State proxies cannot be structured-cloned by the API layer.
      const plainPayload = JSON.parse(JSON.stringify(payload))
      const saved = question
        ? await invoke('questions:update', { id: question.id, data: plainPayload })
        : await invoke('questions:create', plainPayload)
      baseline = formSnapshot()
      if (!question && action === 'next') {
        resetForNextQuestion()
        toast.success('題目已新增，可以繼續建立下一題')
      } else {
        toast.success(isEdit ? '題目已更新' : '題目已新增')
        onSaved?.(saved, action)
      }
    } catch (error) {
      // Keep the form untouched so nothing typed is lost.
      toast.error('儲存失敗', errorMessage(error))
    } finally {
      saving = false
    }
  }

  function resetForNextQuestion(): void {
    stem = emptyContent()
    options = [makeOption(), makeOption(), makeOption(), makeOption()]
    answerOptionIds = []
    booleanAnswer = 'O'
    textAnswer = ''
    explanation = emptyContent()
    attempted = false
    baseline = formSnapshot()
  }

  let leavingConfirmed = false

  async function cancel(): Promise<void> {
    if (dirty) {
      const confirmed = await confirm({
        title: '放棄未儲存的變更？',
        message: '這道題目還有尚未儲存的內容。要放棄變更並離開嗎？',
        confirmLabel: '放棄變更',
        danger: true,
      })
      if (!confirmed) return
      leavingConfirmed = true
    }
    await router.navigate('/questions')
  }

  const removeLeaveGuard = router.onLeave(async () => {
    if (leavingConfirmed) return true
    if (!dirty) return true
    return await confirm({
      title: '放棄未儲存的變更？',
      message: '這道題目還有尚未儲存的內容。要放棄變更並離開嗎？',
      confirmLabel: '放棄變更',
      danger: true,
    })
  })

  onDestroy(removeLeaveGuard)

  onMount(() => {
    void (async () => {
      try {
        taxonomy = await invoke('taxonomy:list', undefined)
      } catch {
        // taxonomy is optional for editing
      }
    })()
  })
</script>

<div class="question-form">
  <header class="page-header">
    <div>
      <h1 class="page-title">{isEdit ? '編輯題目' : '新增題目'}</h1>
      <div class="page-subtitle">{isEdit ? `題目 #${question?.id}` : '建立文字與數學公式混合的題目'}</div>
    </div>
    <div class="row">
      {#if dirty}
        <span class="badge badge-warning">未儲存</span>
      {/if}
      <button class="btn" onclick={() => void cancel()}>取消</button>
      <button class="btn btn-primary" disabled={saving} onclick={() => void save('return')}>
        <AppIcon name="save" size={14} />
        {saving ? '儲存中…' : isEdit ? '儲存變更' : '儲存題目'}
      </button>
    </div>
  </header>

  <div class="page-scroll form-scroll">
    <section class="card form-section">
      <div class="section-head">
        <h2 class="section-title">題目內容</h2>
        <button class="btn btn-sm" onclick={() => (ocrOpen = true)}>
          <AppIcon name="scan" size={13} /> 從 OCR 匯入公式
        </button>
      </div>
      <div class="field">
        <span class="field-label">題幹</span>
        <ContentEditor bind:value={stem} autofocus placeholder="輸入題目文字，或加入數學公式區塊…" />
      </div>
    </section>

    <section class="card form-section">
      <div class="section-head">
        <h2 class="section-title">題型與答案</h2>
        <div class="type-switch" role="tablist" aria-label="題型">
          {#each typeOptions as option (option.value)}
            <button
              class="type-tab {type === option.value ? 'type-tab-active' : ''}"
              role="tab"
              aria-selected={type === option.value}
              onclick={() => changeType(option.value)}
            >
              {option.label}
            </button>
          {/each}
        </div>
      </div>

      {#if type === 'multiple_choice'}
        <div class="field">
          <div class="row">
            <span class="field-label">選項</span>
            <div class="spacer"></div>
            <button class="btn btn-sm" disabled={options.length >= 26} onclick={addOption}>
              <AppIcon name="plus" size={12} /> 新增選項
            </button>
          </div>
          <div class="options-list">
            {#each options as option, index (option.id)}
              <div class="option-row">
                <div class="option-label">
                  <input
                    type="checkbox"
                    checked={answerOptionIds.includes(option.id)}
                    aria-label={`設為答案 ${optionLabel(index)}`}
                    onchange={() => toggleAnswer(option.id)}
                  />
                  <span>{optionLabel(index)}</span>
                </div>
                <div class="option-editor">
                  <ContentEditor bind:value={option.content} compact placeholder="選項內容…" />
                </div>
                <button
                  class="btn btn-sm btn-ghost"
                  disabled={options.length <= 2}
                  title="刪除選項"
                  onclick={() => removeOption(index)}
                >
                  <AppIcon name="trash" size={12} />
                </button>
              </div>
            {/each}
          </div>
          <div class="field-hint">勾選左側方框以標記正確答案（可多選）。</div>
        </div>
      {:else if type === 'true_false'}
        <div class="field">
          <span class="field-label">答案</span>
          <div class="row">
            <label class="radio-pill {booleanAnswer === 'O' ? 'radio-pill-active' : ''}">
              <input bind:group={booleanAnswer} type="radio" value="O" /> ○ 是
            </label>
            <label class="radio-pill {booleanAnswer === 'X' ? 'radio-pill-active' : ''}">
              <input bind:group={booleanAnswer} type="radio" value="X" /> × 非
            </label>
          </div>
        </div>
      {:else}
        <div class="field">
          <label class="field-label" for="question-text-answer">參考答案</label>
          <textarea id="question-text-answer" bind:value={textAnswer} class="textarea" rows="2" placeholder="輸入答案，可包含 LaTeX…"></textarea>
        </div>
      {/if}
    </section>

    <section class="card form-section">
      <h2 class="section-title">分類與標籤</h2>
      <div class="field">
        <label class="field-label" for="question-subject">科目</label>
        <select id="question-subject" bind:value={subjectId} class="select">
          <option value={null}>未分類</option>
          {#each taxonomy.subjects as subject (subject.id)}
            <option value={subject.id}>{subject.name}</option>
          {/each}
        </select>
      </div>
      <div class="field">
        <span class="field-label">標籤</span>
        <TagInput bind:value={tags} available={taxonomy.tags.map((tag) => tag.name)} />
        <span class="field-hint">標籤有助於日後搜尋與分類。</span>
      </div>
    </section>

    <section class="card form-section">
      <h2 class="section-title">解析（選填）</h2>
      <ContentEditor bind:value={explanation} placeholder="解題說明、補充公式…" />
    </section>

    {#if validationErrors.length > 0}
      <div class="validation-box" role="alert">
        <AppIcon name="alert" size={14} />
        <ul>
          {#each validationErrors as error (error)}
            <li>{error}</li>
          {/each}
        </ul>
      </div>
    {/if}

    <div class="form-footer">
      {#if isEdit}
        <button class="btn btn-primary btn-lg" disabled={saving} onclick={() => void save('return')}>
          {saving ? '儲存中…' : '儲存變更'}
        </button>
      {:else}
        <button class="btn btn-lg" disabled={saving} onclick={() => void save('next')}>
          {saving ? '儲存中…' : '儲存並新增下一題'}
        </button>
        <button class="btn btn-primary btn-lg" disabled={saving} onclick={() => void save('return')}>
          {saving ? '儲存中…' : '儲存並返回題庫'}
        </button>
      {/if}
    </div>
  </div>

  <AppModal open={ocrOpen} title="OCR 公式辨識" size="xl" onClose={() => (ocrOpen = false)}>
    <OcrWorkspace insertMode onInsert={insertFromOcr} />
  </AppModal>
</div>

<style>
  .question-form {
    display: flex;
    flex-direction: column;
    height: 100%;
  }

  .form-scroll {
    max-width: 920px;
    width: 100%;
    margin: 0 auto;
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .form-section {
    padding: 16px 18px;
    display: flex;
    flex-direction: column;
    gap: 12px;
  }

  .section-head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
  }

  .section-title {
    font-size: 14px;
    font-weight: 650;
  }

  .type-switch {
    display: inline-flex;
    padding: 2px;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
  }

  .type-tab {
    height: 26px;
    padding: 0 12px;
    border: none;
    border-radius: 4px;
    background: transparent;
    font-size: 12.5px;
    color: var(--ink-2);
    cursor: pointer;
  }

  .type-tab-active {
    background: var(--surface);
    color: var(--ink);
    font-weight: 600;
    box-shadow: var(--shadow-1);
  }

  .options-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .option-row {
    display: flex;
    gap: 8px;
    align-items: flex-start;
  }

  .option-label {
    display: flex;
    align-items: center;
    gap: 6px;
    padding-top: 7px;
    font-weight: 650;
    font-size: 12.5px;
    min-width: 34px;
  }

  .option-editor {
    flex: 1;
    min-width: 0;
  }

  .radio-pill {
    display: inline-flex;
    align-items: center;
    gap: 6px;
    height: 30px;
    padding: 0 14px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    cursor: pointer;
    font-size: 13px;
  }

  .radio-pill input {
    display: none;
  }

  .radio-pill-active {
    border-color: var(--accent);
    background: var(--accent-soft);
    color: var(--accent-strong);
    font-weight: 600;
  }

  .validation-box {
    display: flex;
    gap: 8px;
    padding: 10px 12px;
    border: 1px solid var(--danger-line);
    border-radius: var(--radius-sm);
    background: var(--danger-soft);
    color: var(--danger);
    font-size: 12.5px;
  }

  .validation-box ul {
    margin: 0;
    padding-left: 16px;
  }

  .form-footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    padding: 4px 0 20px;
  }
</style>
