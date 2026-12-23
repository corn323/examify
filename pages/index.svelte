<script lang="ts">
  import { onMount } from 'svelte'
  import AppIcon from '@/components/ui/AppIcon.svelte'
  import MathRenderer from '@/components/math/MathRenderer.svelte'
  import { invoke } from '@/lib/api'
  import { router } from '@/router.svelte'
  import { QUESTION_TYPE_LABELS } from '@/shared/question'
  import type { QuestionStats, QuestionType } from '@/shared/question'
  import type { ExamSummary } from '@/shared/exam'

  let stats = $state<QuestionStats | null>(null)
  let recentExams = $state<ExamSummary[]>([])
  let loading = $state(true)
  let loadingExams = $state(true)

  function typeLabel(type: QuestionType): string {
    return QUESTION_TYPE_LABELS[type]
  }

  function formatDate(iso: string): string {
    try {
      return new Date(iso).toLocaleDateString('zh-TW', { month: 'short', day: 'numeric' })
    } catch {
      return iso
    }
  }

  onMount(() => {
    void (async () => {
      try {
        stats = await invoke('questions:stats', undefined)
      } catch (error) {
        console.error(error)
      } finally {
        loading = false
      }

      try {
        const exams = await invoke('exams:list', undefined)
        recentExams = exams.slice(0, 5)
      } catch (error) {
        console.error(error)
      } finally {
        loadingExams = false
      }
    })()
  })
</script>

<div class="page">
  <header class="page-header">
    <div>
      <h1 class="page-title">首頁</h1>
      <div class="page-subtitle">從新增題目開始，整理題庫，再組成考卷</div>
    </div>
    <button class="btn btn-primary" onclick={() => void router.navigate('/questions/new')}>
      <AppIcon name="plus" size={14} /> 新增題目
    </button>
  </header>

  <div class="page-scroll">
    <section class="workflow-band" aria-label="開始工作">
      <a href="#/questions/new" class="workflow-cell workflow-primary">
        <span class="workflow-icon"><AppIcon name="plus" size={17} /></span>
        <span class="workflow-title">新增題目</span>
        <span class="workflow-desc">輸入文字與數學公式，或從圖片辨識公式。</span>
      </a>
      <a href="#/questions" class="workflow-cell">
        <span class="workflow-icon"><AppIcon name="library" size={17} /></span>
        <span class="workflow-title">題庫</span>
        <span class="workflow-desc">搜尋、篩選與整理已建立的題目。</span>
      </a>
      <a href="#/exams" class="workflow-cell">
        <span class="workflow-icon"><AppIcon name="exam" size={17} /></span>
        <span class="workflow-title">考卷</span>
        <span class="workflow-desc">挑選題目、套用範本並匯出 DOCX。</span>
      </a>
    </section>

    <div class="recent-grid">
      <section class="recent-column">
        <div class="section-head">
          <h2 class="section-title">最近題目</h2>
          <a class="section-link" href="#/questions">
            查看題庫{#if stats}（{stats.total} 題）{/if}
          </a>
        </div>

        {#if loading}
          <div class="card loading-list">
            <div class="loading-line"></div>
            <div class="loading-line"></div>
            <div class="loading-line"></div>
          </div>
        {:else if !stats || stats.recentQuestions.length === 0}
          <div class="card empty-state">
            <div class="empty-state-title">題庫還是空的</div>
            <div>建立第一道題目後，最近新增的題目會顯示在這裡。</div>
            <button class="btn" onclick={() => void router.navigate('/questions/new')}>新增第一道題目</button>
          </div>
        {:else}
          <div class="card recent-list">
            {#each stats.recentQuestions as question (question.id)}
              <a href={`#/questions/${question.id}`} class="recent-row">
                <span class="badge">{typeLabel(question.type)}</span>
                <span class="recent-stem"><MathRenderer content={question.stem} /></span>
                <span class="recent-date">{formatDate(question.createdAt)}</span>
              </a>
            {/each}
          </div>
        {/if}
      </section>

      <section class="recent-column">
        <div class="section-head">
          <h2 class="section-title">最近考卷</h2>
          <a class="section-link" href="#/exams">查看考卷</a>
        </div>

        {#if loadingExams}
          <div class="card loading-list">
            <div class="loading-line"></div>
            <div class="loading-line"></div>
          </div>
        {:else if recentExams.length === 0}
          <div class="card empty-state">
            <div class="empty-state-title">尚未建立考卷</div>
            <div>把題庫中的題目組成一份考卷，或先建立空白考卷。</div>
            <button class="btn" onclick={() => void router.navigate('/exams/new')}>建立第一份考卷</button>
          </div>
        {:else}
          <div class="card recent-list">
            {#each recentExams as exam (exam.id)}
              <a href={`#/exams/${exam.id}`} class="recent-row">
                <span class="exam-icon"><AppIcon name="exam" size={14} /></span>
                <span class="recent-stem exam-title">{exam.title}</span>
                <span class="recent-date">{exam.itemCount} 題 · {formatDate(exam.updatedAt)}</span>
              </a>
            {/each}
          </div>
        {/if}
      </section>
    </div>
  </div>
</div>

<style>
  .workflow-band {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    margin-bottom: 22px;
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--surface);
    box-shadow: var(--shadow-1);
    overflow: hidden;
  }

  .workflow-cell {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 3px;
    min-width: 0;
    padding: 16px 18px;
    border-right: 1px solid var(--line);
    color: var(--ink);
  }

  .workflow-cell:last-child {
    border-right: none;
  }

  .workflow-cell:hover {
    background: var(--surface-2);
    text-decoration: none;
  }

  .workflow-primary {
    background: var(--accent-soft);
  }

  .workflow-primary:hover {
    background: var(--accent-soft);
    box-shadow: inset 0 0 0 1px var(--accent);
  }

  .workflow-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 30px;
    height: 30px;
    margin-bottom: 5px;
    border-radius: 7px;
    background: var(--surface);
    color: var(--accent-strong);
  }

  .workflow-title {
    font-size: 13.5px;
    font-weight: 650;
  }

  .workflow-desc {
    color: var(--ink-2);
    font-size: 12px;
    line-height: 1.5;
  }

  .recent-grid {
    display: grid;
    grid-template-columns: minmax(0, 1.35fr) minmax(0, 1fr);
    gap: 18px;
    align-items: start;
  }

  .recent-column {
    min-width: 0;
  }

  .section-head {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 8px;
  }

  .section-title {
    font-size: 13.5px;
    font-weight: 650;
  }

  .section-link {
    font-size: 12px;
    color: var(--ink-2);
    white-space: nowrap;
  }

  .section-link:hover {
    color: var(--accent-strong);
  }

  .recent-list {
    overflow: hidden;
  }

  .recent-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 9px 13px;
    border-bottom: 1px solid var(--line);
    color: var(--ink);
    font-size: 13px;
  }

  .recent-row:last-child {
    border-bottom: none;
  }

  .recent-row:hover {
    background: var(--surface-2);
    text-decoration: none;
  }

  .recent-stem {
    flex: 1;
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .recent-stem :global(.math-content) {
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .exam-icon {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 24px;
    height: 24px;
    flex: 0 0 auto;
    border-radius: 6px;
    background: var(--surface-2);
    color: var(--ink-2);
  }

  .exam-title {
    font-weight: 500;
  }

  .recent-date {
    flex: 0 0 auto;
    color: var(--ink-3);
    font-size: 11.5px;
    text-align: right;
  }

  .empty-state .btn {
    margin-top: 4px;
  }

  .loading-list {
    padding: 16px 14px;
    display: flex;
    flex-direction: column;
    gap: 10px;
  }

  .loading-line {
    height: 12px;
    border-radius: 6px;
    background: var(--surface-3);
  }

  .loading-line:nth-child(2) {
    width: 82%;
  }

  .loading-line:nth-child(3) {
    width: 64%;
  }

  @media (max-width: 980px) {
    .recent-grid {
      grid-template-columns: 1fr;
    }
  }

  @media (max-width: 860px) {
    .workflow-band {
      grid-template-columns: 1fr;
    }

    .workflow-cell {
      border-right: none;
      border-bottom: 1px solid var(--line);
    }

    .workflow-cell:last-child {
      border-bottom: none;
    }
  }
</style>
