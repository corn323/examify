<script lang="ts">
  import { invoke } from '@/lib/api'

  let {
    assetId,
    alt = '',
    class: className,
  }: { assetId: string; alt?: string; class?: string } = $props()

  let objectUrl = $state<string | null>(null)

  $effect(() => {
    const id = assetId
    let cancelled = false
    void (async () => {
      try {
        const payload = await invoke('files:read-asset', { assetId: id })
        if (cancelled) return
        if (!payload) {
          objectUrl = null
          return
        }
        const blob = new Blob([payload.data as BlobPart], { type: payload.mimeType })
        objectUrl = URL.createObjectURL(blob)
      } catch {
        if (!cancelled) objectUrl = null
      }
    })()
    return () => {
      cancelled = true
      if (objectUrl) {
        URL.revokeObjectURL(objectUrl)
        objectUrl = null
      }
    }
  })
</script>

{#if objectUrl}
  <img src={objectUrl} {alt} class={className} />
{:else}
  <span class="muted">[圖片]</span>
{/if}
