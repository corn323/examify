<script lang="ts">
  import type { Snippet } from 'svelte'
  import { fade } from 'svelte/transition'
  import AppIcon from '@/components/ui/AppIcon.svelte'

  let {
    open,
    title,
    size = 'md',
    onClose,
    children,
    footer,
  }: {
    open: boolean
    title: string
    size?: 'sm' | 'md' | 'lg' | 'xl'
    onClose: () => void
    children?: Snippet
    footer?: Snippet
  } = $props()

  const titleId = $props.id()
  let panel = $state<HTMLElement | null>(null)
  let previousFocus: HTMLElement | null = null

  function focusableElements(): HTMLElement[] {
    if (!panel) return []
    return Array.from(
      panel.querySelectorAll<HTMLElement>(
        'button:not([disabled]), [href], input:not([disabled]), select:not([disabled]), textarea:not([disabled]), [tabindex]:not([tabindex="-1"])',
      ),
    )
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === 'Escape' && open) {
      onClose()
      return
    }
    if (event.key !== 'Tab' || !open) return
    const items = focusableElements()
    if (items.length === 0) return
    const first = items[0]
    const last = items[items.length - 1]
    if (!first || !last) return
    if (event.shiftKey && document.activeElement === first) {
      event.preventDefault()
      last.focus()
    } else if (!event.shiftKey && document.activeElement === last) {
      event.preventDefault()
      first.focus()
    }
  }

  $effect(() => {
    if (open) {
      previousFocus = document.activeElement instanceof HTMLElement ? document.activeElement : null
      window.addEventListener('keydown', onKeydown)
      const items = focusableElements()
      ;(items[0] ?? panel)?.focus()
    } else {
      window.removeEventListener('keydown', onKeydown)
      previousFocus?.focus()
      previousFocus = null
    }
    return () => {
      window.removeEventListener('keydown', onKeydown)
    }
  })
</script>

{#if open}
  <div
    class="modal-overlay"
    role="presentation"
    transition:fade={{ duration: 150 }}
    onmousedown={(event) => {
      if (event.target === event.currentTarget) onClose()
    }}
  >
    <div
      bind:this={panel}
      class="modal-panel modal-{size}"
      role="dialog"
      aria-modal="true"
      aria-labelledby={titleId}
      tabindex="-1"
    >
      <header class="modal-header">
        <div class="modal-title" id={titleId}>{title}</div>
        <button class="modal-close" aria-label="關閉" onclick={onClose}>
          <AppIcon name="x" size={15} />
        </button>
      </header>
      <div class="modal-body">
        {@render children?.()}
      </div>
      {#if footer}
        <footer class="modal-footer">
          {@render footer()}
        </footer>
      {/if}
    </div>
  </div>
{/if}

<style>
  .modal-overlay {
    position: fixed;
    inset: 0;
    z-index: 800;
    display: flex;
    align-items: center;
    justify-content: center;
    padding: 24px;
    background: var(--overlay);
    overscroll-behavior: contain;
  }

  .modal-panel {
    display: flex;
    flex-direction: column;
    max-height: calc(100vh - 48px);
    width: 100%;
    border-radius: var(--radius-lg);
    background: var(--surface);
    box-shadow: var(--shadow-2);
  }

  .modal-sm {
    max-width: 440px;
  }

  .modal-md {
    max-width: 620px;
  }

  .modal-lg {
    max-width: 860px;
  }

  .modal-xl {
    max-width: 1100px;
  }

  .modal-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 12px;
    padding: 14px 18px;
    border-bottom: 1px solid var(--line);
  }

  .modal-title {
    font-size: 15px;
    font-weight: 650;
  }

  .modal-close {
    border: none;
    background: transparent;
    color: var(--ink-3);
    cursor: pointer;
    padding: 4px;
    border-radius: var(--radius-sm);
  }

  .modal-close:hover {
    background: var(--surface-3);
    color: var(--ink);
  }

  .modal-body {
    padding: 18px;
    overflow-y: auto;
    overscroll-behavior: contain;
  }

  .modal-footer {
    display: flex;
    justify-content: flex-end;
    gap: 8px;
    padding: 12px 18px;
    border-top: 1px solid var(--line);
  }
</style>
