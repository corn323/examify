<script lang="ts">
  import { onMount } from 'svelte'
  import { errorMessage, invoke, tryInvoke } from '@/lib/api'
  import { toast } from '@/stores/toast.svelte'
  import { router } from '@/router.svelte'
  import { createDefaultExamSettings } from '@/shared/defaults'
  import type { ExamItemInput } from '@/shared/exam'

  onMount(() => {
    void (async () => {
      try {
        const idsParam = router.query.get('ids')
        const ids = idsParam
          ? idsParam
              .split(',')
              .map((part) => Number(part))
              .filter((id) => Number.isInteger(id) && id > 0)
          : []

        const templates = (await tryInvoke('templates:list', undefined)) ?? []
        const template = templates.find((entry) => entry.isDefault) ?? null
        const settings = template ? structuredClone(template.settings) : createDefaultExamSettings()

        const items: ExamItemInput[] = []
        for (const id of ids) {
          const question = await tryInvoke('questions:get', { id })
          if (!question) continue
          items.push({
            questionId: question.id,
            points: null,
            snapshot: {
              stem: question.stem,
              type: question.type,
              options: question.options,
              answer: question.answer,
            },
          })
        }

        const exam = await invoke('exams:create', {
          title: '未命名考卷',
          templateId: template?.id ?? null,
          settings,
          items,
        })
        router.replace(`/exams/${exam.id}`)
      } catch (error) {
        toast.error('無法建立考卷', errorMessage(error))
        await router.navigate('/exams')
      }
    })()
  })
</script>

<div class="page">
  <div class="page-scroll">
    <div class="card empty-state">正在建立考卷…</div>
  </div>
</div>
