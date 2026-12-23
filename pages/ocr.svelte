<script lang="ts">
  import { onMount } from 'svelte'
  import OcrWorkspace from '@/components/ocr/OcrWorkspace.svelte'
  import { tryInvoke } from '@/lib/api'
  import { setPendingStem } from '@/stores/pending-draft.svelte'
  import { router } from '@/router.svelte'
  import type { OcrRecord } from '@/shared/entities'

  let history = $state<OcrRecord[]>([])

  function createQuestionFromOcr(latex: string): void {
    setPendingStem({ version: 1, blocks: [{ type: 'display_math', latex }] })
    void router.navigate('/questions/new')
  }

  onMount(() => {
    void (async () => {
      history = (await tryInvoke('ocr:history', { limit: 10 })) ?? []
    })()
  })
</script>

<div class="page">
  <header class="page-header">
    <div>
      <h1 class="page-title">OCR 公式辨識</h1>
      <div class="page-subtitle">本機推論，不需網路，一般 CPU 即可執行</div>
    </div>
  </header>
  <div class="page-scroll">
    <OcrWorkspace onCreateQuestion={createQuestionFromOcr} onInsert={createQuestionFromOcr} />

    {#if history.length > 0}
      <section class="history-section">
        <h2 class="history-title">最近辨識紀錄</h2>
        <ul class="history-list card">
          {#each history as record (record.id)}
            <li class="history-row">
              <span class="mono history-latex">{record.latex}</span>
              <span class="badge">{(record.elapsedMs / 1000).toFixed(1)}s</span>
              <span class="muted history-date">{new Date(record.createdAt).toLocaleString('zh-TW')}</span>
            </li>
          {/each}
        </ul>
      </section>
    {/if}
  </div>
</div>

<style>
  .history-section {
    margin-top: 22px;
  }

  .history-title {
    font-size: 13px;
    font-weight: 650;
    margin-bottom: 8px;
    color: var(--ink-2);
  }

  .history-list {
    list-style: none;
    margin: 0;
    padding: 0;
  }

  .history-row {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 8px 12px;
    border-bottom: 1px solid var(--line);
    font-size: 12.5px;
  }

  .history-row:last-child {
    border-bottom: none;
  }

  .history-latex {
    flex: 1;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }

  .history-date {
    font-size: 11.5px;
  }
</style>
