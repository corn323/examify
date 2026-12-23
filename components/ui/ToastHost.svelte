<script lang="ts">
  import { fly } from 'svelte/transition'
  import AppIcon from '@/components/ui/AppIcon.svelte'
  import { toast, type ToastKind } from '@/stores/toast.svelte'

  function iconFor(kind: ToastKind): string {
    switch (kind) {
      case 'success':
        return 'check'
      case 'error':
        return 'alert'
      case 'warning':
        return 'alert'
      default:
        return 'info'
    }
  }
</script>

<div class="toast-host" aria-live="polite">
  {#each toast.items as item (item.id)}
    <div
      class="toast toast-{item.kind}"
      role="status"
      in:fly={{ y: 6, duration: 180 }}
      out:fly={{ y: 6, duration: 180 }}
    >
      <AppIcon name={iconFor(item.kind)} size={15} />
      <div class="toast-body">
        <div class="toast-message">{item.message}</div>
        {#if item.details}
          <div class="toast-details">{item.details}</div>
        {/if}
      </div>
      <button class="toast-close" aria-label="關閉通知" onclick={() => toast.dismiss(item.id)}>
        <AppIcon name="x" size={13} />
      </button>
    </div>
  {/each}
</div>

<style>
  .toast-host {
    position: fixed;
    right: 18px;
    bottom: 18px;
    z-index: 1000;
    display: flex;
    flex-direction: column;
    gap: 8px;
    max-width: 380px;
  }

  .toast {
    display: flex;
    align-items: flex-start;
    gap: 9px;
    padding: 10px 12px;
    border-radius: var(--radius);
    border: 1px solid var(--line);
    background: var(--surface);
    box-shadow: var(--shadow-2);
    font-size: 13px;
  }

  .toast-success {
    border-left: 3px solid var(--success);
  }

  .toast-error {
    border-left: 3px solid var(--danger);
  }

  .toast-warning {
    border-left: 3px solid var(--warning);
  }

  .toast-info {
    border-left: 3px solid var(--accent);
  }

  .toast-body {
    flex: 1;
    min-width: 0;
  }

  .toast-message {
    font-weight: 550;
  }

  .toast-details {
    margin-top: 2px;
    color: var(--ink-3);
    font-size: 12px;
    overflow-wrap: anywhere;
  }

  .toast-close {
    border: none;
    background: transparent;
    color: var(--ink-3);
    cursor: pointer;
    padding: 2px;
  }
</style>
