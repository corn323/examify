<script lang="ts">
  import AppIcon from '@/components/ui/AppIcon.svelte'

  let {
    value = $bindable([]),
    available,
  }: { value?: string[]; available: string[] } = $props()

  let draft = $state('')
  let showSuggestions = $state(false)
  let input = $state<HTMLInputElement | null>(null)

  const filteredSuggestions = $derived.by(() => {
    const query = draft.trim().toLowerCase()
    return available
      .filter((tag) => !value.includes(tag))
      .filter((tag) => !query || tag.toLowerCase().includes(query))
      .slice(0, 8)
  })

  function add(tag: string): void {
    const next = tag.trim()
    if (!next || value.includes(next)) {
      draft = ''
      return
    }
    value = [...value, next]
    draft = ''
    showSuggestions = true
    input?.focus()
  }

  function commitDraft(): void {
    add(draft)
  }

  function remove(tag: string): void {
    value = value.filter((item) => item !== tag)
  }

  function handleBackspace(): void {
    if (draft) return
    const last = value[value.length - 1]
    if (last) remove(last)
  }

  function onKeydown(event: KeyboardEvent): void {
    if (event.key === 'Enter' || event.key === ',') {
      event.preventDefault()
      commitDraft()
      return
    }
    if (event.key === 'Backspace') handleBackspace()
  }

  function onBlur(): void {
    setTimeout(() => {
      showSuggestions = false
    }, 120)
  }
</script>

<div class="tag-input">
  <div class="tag-chips">
    {#each value as tag (tag)}
      <span class="tag-chip">
        {tag}
        <button type="button" class="chip-remove" aria-label={`移除標籤 ${tag}`} onclick={() => remove(tag)}>
          <AppIcon name="x" size={10} />
        </button>
      </span>
    {/each}
    <input
      bind:this={input}
      bind:value={draft}
      class="tag-entry"
      placeholder={value.length === 0 ? '輸入標籤後按 Enter…' : '新增標籤…'}
      onkeydown={onKeydown}
      oninput={() => (showSuggestions = true)}
      onfocus={() => (showSuggestions = true)}
      onblur={onBlur}
    />
  </div>
  {#if showSuggestions && filteredSuggestions.length > 0}
    <div class="tag-suggestions">
      {#each filteredSuggestions as suggestion (suggestion)}
        <button type="button" class="tag-suggestion" onmousedown={(event) => { event.preventDefault(); add(suggestion) }}>
          {suggestion}
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .tag-input {
    position: relative;
  }

  .tag-chips {
    display: flex;
    flex-wrap: wrap;
    gap: 6px;
    align-items: center;
    min-height: 34px;
    padding: 4px 8px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    background: var(--surface);
  }

  .tag-chips:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }

  .tag-chip {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    height: 22px;
    padding: 0 4px 0 8px;
    border-radius: 999px;
    background: var(--accent-soft);
    color: var(--accent-strong);
    font-size: 12px;
    font-weight: 600;
  }

  .chip-remove {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 16px;
    height: 16px;
    border: none;
    border-radius: 50%;
    background: transparent;
    color: inherit;
    cursor: pointer;
  }

  .chip-remove:hover {
    background: var(--line);
  }

  .tag-entry {
    flex: 1;
    min-width: 120px;
    border: none;
    outline: none;
    background: transparent;
    font-family: inherit;
    font-size: 13px;
    height: 24px;
  }

  .tag-suggestions {
    position: absolute;
    top: calc(100% + 4px);
    left: 0;
    right: 0;
    z-index: 30;
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
    padding: 6px;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--surface);
    box-shadow: var(--shadow-2);
  }

  .tag-suggestion {
    border: 1px solid var(--line);
    border-radius: 999px;
    background: var(--surface-2);
    padding: 2px 9px;
    font-size: 12px;
    cursor: pointer;
  }

  .tag-suggestion:hover {
    border-color: var(--accent);
    color: var(--accent-strong);
  }
</style>
