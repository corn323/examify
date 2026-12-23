<script lang="ts">
  import MathRenderer from '@/components/math/MathRenderer.svelte'
  import type { Exam, ExamSettings, PaperBlock } from '@/shared/exam'
  import { optionLabel, questionNumberLabel } from '@/shared/exam'
  import { answerSummaryText } from '@/shared/question'

  let { block, exam, settings }: { block: PaperBlock; exam: Exam; settings: ExamSettings } = $props()

  const item = $derived(block.kind === 'question' ? exam.items[block.index] : undefined)
  const perRow = $derived(Math.max(1, Math.min(4, settings.layout.optionsPerRow)))
  const numberLabel = $derived(block.kind === 'question' ? questionNumberLabel(block.index, settings) : '')
  const pointsLabel = $derived.by(() => {
    if (!settings.layout.showPoints) return ''
    const points = item?.points
    return points !== null && points !== undefined ? `（${points} 分）` : ''
  })

  const infoLine = $derived.by(() => {
    const { subject, grade, className, examDate } = settings.info
    const parts: string[] = []
    if (subject) parts.push(`科目：${subject}`)
    if (grade) parts.push(`年級：${grade}`)
    if (className) parts.push(`班級：${className}`)
    if (examDate) parts.push(`日期：${examDate}`)
    return parts.join('　')
  })

  const studentLine = $derived.by(() => {
    const parts: string[] = []
    if (settings.info.showStudentName) parts.push('姓名：____________')
    if (settings.info.showSeatNumber) parts.push('座號：______')
    return parts.join('　　')
  })

  const cssVars = $derived(
    [
      `--body-size: ${settings.typography.bodySize}`,
      `--title-size: ${settings.typography.titleSize}`,
      `--option-size: ${settings.typography.optionSize}`,
      `--line-spacing: ${settings.typography.lineSpacing}`,
      `--question-spacing: ${settings.typography.questionSpacing}`,
      `--indent-options: ${settings.layout.indentOptions ? '6mm' : '0mm'}`,
    ].join('; '),
  )
</script>

<div class="paper-block" style={cssVars}>
  {#if block.kind === 'title'}
    {#if settings.info.schoolName}
      <div class="title-school">{settings.info.schoolName}</div>
    {/if}
    <h1 class="title-main">{settings.info.examTitle || '考試試卷'}</h1>
    {#if infoLine}
      <div class="title-info">{infoLine}</div>
    {/if}
    {#if studentLine}
      <div class="title-info">{studentLine}</div>
    {/if}
  {:else if block.kind === 'instructions' && settings.info.instructions}
    <div class="instructions">說明：{settings.info.instructions}</div>
  {:else if block.kind === 'section-heading'}
    <div class="section-heading">{settings.layout.sectionHeading}</div>
  {:else if block.kind === 'question' && item}
    <div class="question">
      <div class="stem">
        <span class="q-number">{numberLabel}{pointsLabel}</span>
        <MathRenderer content={item.snapshot.stem} class="q-content" />
      </div>
      {#if item.snapshot.options.length}
        <div class="options" style="grid-template-columns: repeat({perRow}, minmax(0, 1fr))">
          {#each item.snapshot.options as option, optIndex (option.id)}
            <div class="option">
              <span class="opt-label">{optionLabel(optIndex, settings)}</span>
              <MathRenderer content={option.content} inline class="opt-content" />
            </div>
          {/each}
        </div>
      {/if}
    </div>
  {:else if block.kind === 'answers'}
    <div class="answers">
      <div class="answers-title">答案</div>
      {#each exam.items as answerItem, index (answerItem.id)}
        <div class="answer-line">
          <span class="answer-number">{questionNumberLabel(index, settings)}</span>
          <span>{answerSummaryText(answerItem.snapshot.answer, answerItem.snapshot.options.map((option) => option.id))}</span>
        </div>
      {/each}
    </div>
  {/if}
</div>

<style>
  .paper-block {
    color: var(--paper-ink);
  }

  .title-school {
    text-align: center;
    font-size: calc(var(--body-size) * 1pt + 2pt);
  }

  .title-main {
    text-align: center;
    font-size: calc(var(--title-size) * 1pt);
    font-weight: 700;
    margin: 2mm 0 1mm;
  }

  .title-info {
    text-align: center;
    font-size: calc(var(--body-size) * 1pt);
  }

  .instructions {
    margin-top: 2mm;
    font-size: calc(var(--body-size) * 1pt - 1pt);
  }

  .section-heading {
    margin-top: 3mm;
    font-weight: 700;
    font-size: calc(var(--body-size) * 1pt + 1pt);
  }

  .question {
    padding-bottom: calc(var(--question-spacing) * 1pt);
  }

  .stem {
    display: flex;
    gap: 1mm;
    font-size: calc(var(--body-size) * 1pt);
    line-height: var(--line-spacing);
  }

  .q-number {
    font-weight: 700;
    flex-shrink: 0;
  }

  :global(.q-content) {
    flex: 1;
    min-width: 0;
  }

  .options {
    display: grid;
    column-gap: 4mm;
    row-gap: 0.5mm;
    margin-top: 0.5mm;
    padding-left: var(--indent-options);
  }

  .option {
    display: flex;
    gap: 1mm;
    font-size: calc(var(--option-size) * 1pt);
    line-height: var(--line-spacing);
    min-width: 0;
  }

  .opt-label {
    flex-shrink: 0;
  }

  :global(.opt-content) {
    min-width: 0;
  }

  .answers {
    margin-top: 2mm;
  }

  .answers-title {
    font-size: calc(var(--title-size) * 1pt - 4pt);
    font-weight: 700;
    margin-bottom: 2mm;
  }

  .answer-line {
    display: flex;
    gap: 2mm;
    font-size: calc(var(--body-size) * 1pt);
    line-height: var(--line-spacing);
  }

  .answer-number {
    min-width: 8mm;
  }
</style>
