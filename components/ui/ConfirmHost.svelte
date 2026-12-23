<script lang="ts">
  import { fade } from 'svelte/transition'
  import { confirmState, settleConfirm } from '@/stores/confirm.svelte'

  const dialog = $derived(confirmState())
  const titleId = $props.id()
  let confirmButton = $state<HTMLButtonElement | null>(null)

  $effect(() => {
    if (dialog.open) confirmButton?.focus()
  })
</script>

<svelte:window
  onkeydown={(event) => {
    if (event.key === 'Escape' && dialog.open) settleConfirm(false)
  }}
/>

{#if dialog.open}
  <div
    class="confirm-overlay"
    role="presentation"
    transition:fade={{ duration: 150 }}
    onclick={(event) => {
      if (event.target === event.currentTarget) settleConfirm(false)
    }}
  >
    <div class="confirm-box" role="alertdialog" aria-modal="true" aria-labelledby={titleId}>
      <div class="confirm-title" id={titleId}>{dialog.title}</div>
      <div class="confirm-message">{dialog.message}</div>
      <div class="confirm-actions">
        <button class="btn" onclick={() => settleConfirm(false)}>{dialog.cancelLabel ?? '取消'}</button>
        <button
          bind:this={confirmButton}
          class="btn {dialog.danger ? 'btn-danger' : 'btn-primary'}"
          onclick={() => settleConfirm(true)}
        >
          {dialog.confirmLabel ?? '確定'}
        </button>
      </div>
    </div>
  </div>
{/if}

<style>
  .confirm-overlay {
    position: fixed;
    inset: 0;
    z-index: 900;
    display: flex;
    align-items: center;
    justify-content: center;
    background: var(--overlay);
    overscroll-behavior: contain;
  }

  .confirm-box {
    width: 380px;
    max-width: calc(100vw - 40px);
    padding: 20px;
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: var(--shadow-2);
  }

  .confirm-title {
    font-size: 15px;
    font-weight: 650;
  }

  .confirm-message {
    margin-top: 8px;
    color: var(--ink-2);
    font-size: 13px;
    white-space: pre-line;
  }

  .confirm-actions {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    margin-top: 18px;
  }
</style>
