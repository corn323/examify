<script lang="ts">
  import { onMount } from 'svelte'
  import QuestionForm from '@/components/questions/QuestionForm.svelte'
  import { errorMessage, invoke } from '@/lib/api'
  import { toast } from '@/stores/toast.svelte'
  import { router } from '@/router.svelte'
  import type { Question } from '@/shared/question'

  let question = $state<Question | null>(null)
  let loading = $state(true)

  function onSaved(): void {
    void router.navigate('/questions')
  }

  onMount(() => {
    void (async () => {
      const id = Number(router.params.id)
      if (!Number.isInteger(id) || id <= 0) {
        loading = false
        return
      }
      try {
        question = await invoke('questions:get', { id })
      } catch (error) {
        toast.error('無法載入題目', errorMessage(error))
      } finally {
        loading = false
      }
    })()
  })
</script>

{#if loading}
  <div class="page">
    <div class="page-scroll card empty-state">載入題目中…</div>
  </div>
{:else if !question}
  <div class="page">
    <div class="page-scroll card empty-state">
      <div class="empty-state-title">找不到這道題目</div>
      <div>它可能已被刪除。</div>
      <button class="btn" onclick={() => void router.navigate('/questions')}>回到題庫</button>
    </div>
  </div>
{:else}
  <QuestionForm {question} {onSaved} />
{/if}
