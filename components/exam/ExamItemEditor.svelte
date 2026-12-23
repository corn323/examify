<script lang="ts">
  import { untrack } from 'svelte'
  import AppIcon from '@/components/ui/AppIcon.svelte'
  import AppModal from '@/components/ui/AppModal.svelte'
  import ContentEditor from '@/components/content/ContentEditor.svelte'
  import type { ExamItemSnapshot } from '@/shared/exam'
  import type { QuestionAnswer, QuestionOption } from '@/shared/question'
  import type { RichContent } from '@/shared/content'

  let {
    open,
    snapshot,
    onClose,
    onSave,
  }: {
    open: boolean
    snapshot: ExamItemSnapshot
    onClose: () => void
    onSave: (snapshot: ExamItemSnapshot) => void
  } = $props()

  function cloneData<T>(value: T): T {
    return JSON.parse(JSON.stringify(value)) as T
  }

  // The editor seeds its fields from the snapshot once; later prop updates
  // must not overwrite what the user is editing.
  const seed = untrack(() => snapshot)

  const type = seed.type
  let stem = $state<RichContent>(cloneData(seed.stem))
  let options = $state<QuestionOption[]>(cloneData(seed.options))
  let answerOptionIds = $state<string[]>(seed.answer.kind === 'choice' ? [...seed.answer.optionIds] : [])
  let booleanAnswer = $state<'O' | 'X'>(seed.answer.kind === 'boolean' ? seed.answer.value : 'O')
  let textAnswer = $state(seed.answer.kind === 'text' ? seed.answer.value : '')

  function toggleAnswer(id: string): void {
    answerOptionIds = answerOptionIds.includes(id)
      ? answerOptionIds.filter((entry) => entry !== id)
      : [...answerOptionIds, id]
  }

  function addOption(): void {
    options = [...options, { id: crypto.randomUUID(), content: { version: 1, blocks: [{ type: 'text', text: '' }] } }]
  }

  function removeOption(index: number): void {
    const removed = options[index]
    options = options.filter((_, position) => position !== index)
    if (removed) answerOptionIds = answerOptionIds.filter((id) => id !== removed.id)
  }

  function buildAnswer(): QuestionAnswer {
    if (type === 'multiple_choice') return { kind: 'choice', optionIds: answerOptionIds }
    if (type === 'true_false') return { kind: 'boolean', value: booleanAnswer }
    return { kind: 'text', value: textAnswer }
  }

  function apply(): void {
    const next: ExamItemSnapshot = {
      stem,
      type,
      options: type === 'multiple_choice' ? options : [],
      answer: buildAnswer(),
    }
    onSave(cloneData(next))
    onClose()
  }
</script>

<AppModal {open} title="編輯題目內容" size="lg" {onClose}>
  <div class="item-editor">
    <div class="field">
      <span class="field-label">題幹</span>
      <ContentEditor bind:value={stem} />
    </div>

    {#if type === 'multiple_choice'}
      <div class="field">
        <div class="row">
          <span class="field-label">選項</span>
          <div class="spacer"></div>
          <button class="btn btn-sm" onclick={addOption}><AppIcon name="plus" size={12} /> 新增選項</button>
        </div>
        <div class="option-editor-list">
          {#each options as option, index (option.id)}
            <div class="option-editor-row">
              <div class="option-label">
                <input
                  type="checkbox"
                  checked={answerOptionIds.includes(option.id)}
                  aria-label={`設為答案 ${String.fromCharCode(65 + index)}`}
                  onchange={() => toggleAnswer(option.id)}
                />
                <span>{String.fromCharCode(65 + index)}</span>
              </div>
              <div class="option-editor-content">
                <ContentEditor bind:value={option.content} compact />
              </div>
              <button class="btn btn-sm btn-ghost" disabled={options.length <= 2} onclick={() => removeOption(index)}>
                <AppIcon name="trash" size={12} />
              </button>
            </div>
          {/each}
        </div>
      </div>
    {/if}

    <div class="field">
      <span class="field-label">答案</span>
      {#if type === 'true_false'}
        <div class="row">
          <label class="radio-pill {booleanAnswer === 'O' ? 'radio-pill-active' : ''}">
            <input bind:group={booleanAnswer} type="radio" value="O" /> ○ 是
          </label>
          <label class="radio-pill {booleanAnswer === 'X' ? 'radio-pill-active' : ''}">
            <input bind:group={booleanAnswer} type="radio" value="X" /> × 非
          </label>
        </div>
      {:else if type !== 'multiple_choice'}
        <input bind:value={textAnswer} class="input" placeholder="參考答案" />
      {:else}
        <div class="field-hint">勾選上方選項左側的方框以設定正確答案。</div>
      {/if}
    </div>
  </div>

  {#snippet footer()}
    <button class="btn" onclick={onClose}>取消</button>
    <button class="btn btn-primary" onclick={apply}>套用</button>
  {/snippet}
</AppModal>

<style>
  .item-editor {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }

  .option-editor-list {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .option-editor-row {
    display: flex;
    gap: 8px;
    align-items: flex-start;
  }

  .option-label {
    display: flex;
    align-items: center;
    gap: 5px;
    padding-top: 8px;
    font-size: 12.5px;
    font-weight: 650;
    min-width: 34px;
  }

  .option-editor-content {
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
</style>
