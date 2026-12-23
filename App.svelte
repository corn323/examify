<script lang="ts">
  import { onMount } from 'svelte'
  import AppTopbar from '@/components/AppTopbar.svelte'
  import ToastHost from '@/components/ui/ToastHost.svelte'
  import ConfirmHost from '@/components/ui/ConfirmHost.svelte'
  import { initTheme } from '@/stores/theme.svelte'
  import { router } from '@/router.svelte'

  function onKeydown(event: KeyboardEvent): void {
    if ((event.ctrlKey || event.metaKey) && !event.shiftKey && !event.altKey && event.key.toLowerCase() === 'n') {
      event.preventDefault()
      void router.navigate('/questions/new')
    }
  }

  const Page = $derived(router.component)

  onMount(() => {
    void initTheme()
    router.start()
  })
</script>

<svelte:window onkeydown={onKeydown} />

<div class="app-shell">
  <AppTopbar />
  <main class="app-main">
    {#if Page}
      <Page />
    {/if}
  </main>
  <ToastHost />
  <ConfirmHost />
</div>

<style>
  .app-shell {
    display: flex;
    flex-direction: column;
    height: 100%;
    overflow: hidden;
  }

  .app-main {
    flex: 1;
    min-height: 0;
    overflow: hidden;
    background: var(--bg);
  }
</style>
