<script lang="ts">
  import QuestionForm from '@/components/questions/QuestionForm.svelte'
  import { takePendingStem } from '@/stores/pending-draft.svelte'
  import { router } from '@/router.svelte'
  import type { Question } from '@/shared/question'

  // The OCR page stores a draft before navigating here, so it is read during
  // setup (not after mount) and the form starts with it.
  const initialStem = takePendingStem()

  function onSaved(_question: Question, action: 'return' | 'next'): void {
    // "next" is handled inside the form (it resets for another question).
    if (action === 'return') void router.navigate('/questions')
  }
</script>

<QuestionForm {initialStem} {onSaved} />
