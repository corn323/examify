<script lang="ts">
  import { onMount, tick } from 'svelte'
  import AppIcon from '@/components/ui/AppIcon.svelte'
  import AssetImage from '@/components/math/AssetImage.svelte'
  import MathInput from '@/components/math/MathInput.svelte'
  import MathRenderer from '@/components/math/MathRenderer.svelte'
  import type { ContentBlock, RichContent } from '@/shared/content'
  import { CONTENT_VERSION, emptyContent } from '@/shared/content'

  let {
    value = $bindable(emptyContent()),
    compact = false,
    placeholder = '尚未輸入內容',
    autofocus = false,
  }: {
    value?: RichContent
    compact?: boolean
    placeholder?: string
    autofocus?: boolean
  } = $props()

  function cloneBlock(block: ContentBlock): ContentBlock {
    return { ...block }
  }

  function editableBlocks(content: RichContent): ContentBlock[] {
    const blocks = content.blocks.map(cloneBlock)
    return blocks.length > 0 ? blocks : [{ type: 'text', text: '' }]
  }

  let root = $state<HTMLElement | null>(null)
  let blocks = $state<ContentBlock[]>(editableBlocks(value))
  let lastEmitted = JSON.stringify(value)

  $effect(() => {
    const serialized = JSON.stringify(value)
    if (serialized === lastEmitted) return
    blocks = editableBlocks(value)
    lastEmitted = serialized
  })

  onMount(() => {
    if (!autofocus) return
    void tick().then(() => {
      root?.querySelector('textarea')?.focus()
    })
  })

  function commit(): void {
    const content: RichContent = { version: CONTENT_VERSION, blocks: blocks.map(cloneBlock) }
    lastEmitted = JSON.stringify(content)
    value = content
  }

  function addBlock(type: 'text' | 'display_math'): void {
    blocks.push(type === 'text' ? { type: 'text', text: '' } : { type: 'display_math', latex: '' })
    commit()
  }

  function removeBlock(index: number): void {
    blocks.splice(index, 1)
    if (blocks.length === 0) blocks.push({ type: 'text', text: '' })
    commit()
  }

  function move(index: number, delta: number): void {
    const target = index + delta
    const block = blocks[index]
    const other = blocks[target]
    if (!block || !other) return
    blocks[index] = other
    blocks[target] = block
    commit()
  }

  function updateText(index: number, event: Event): void {
    const block = blocks[index]
    if (block?.type !== 'text') return
    block.text = (event.target as HTMLTextAreaElement).value
    commit()
  }

  function updateMath(index: number, latex: string): void {
    const block = blocks[index]
    if (block?.type !== 'inline_math' && block?.type !== 'display_math') return
    block.latex = latex
    commit()
  }

  function changeMathType(index: number, event: Event): void {
    const block = blocks[index]
    if (block?.type !== 'inline_math' && block?.type !== 'display_math') return
    const next = (event.target as HTMLSelectElement).value === 'inline_math' ? 'inline_math' : 'display_math'
    blocks[index] = { type: next, latex: block.latex }
    commit()
  }

  function blockLabel(block: ContentBlock): string {
    switch (block.type) {
      case 'text':
        return '文字'
      case 'inline_math':
        return '行內公式'
      case 'display_math':
        return '獨立公式'
      case 'image':
        return '圖片'
    }
  }

  function blockShortLabel(block: ContentBlock): string {
    switch (block.type) {
      case 'text':
        return 'T'
      case 'inline_math':
        return 'ƒ'
      case 'display_math':
        return 'Σ'
      case 'image':
        return '▣'
    }
  }
</script>

<div bind:this={root} class="content-editor {compact ? 'compact' : ''}">
  {#if blocks.length === 0}
    <div class="content-empty">
      <span class="muted">{placeholder}</span>
    </div>
  {/if}

  {#each blocks as block, index (index)}
    <div class="block-row block-{block.type}">
      <div class="block-controls">
        <span class="block-type" title={blockLabel(block)}>{blockShortLabel(block)}</span>
        <button class="icon-btn" title="上移" disabled={index === 0} onclick={() => move(index, -1)}>
          <AppIcon name="arrow-up" size={12} />
        </button>
        <button class="icon-btn" title="下移" disabled={index === blocks.length - 1} onclick={() => move(index, 1)}>
          <AppIcon name="arrow-down" size={12} />
        </button>
        <button class="icon-btn icon-danger" title="刪除區塊" onclick={() => removeBlock(index)}>
          <AppIcon name="trash" size={12} />
        </button>
      </div>

      <div class="block-body">
        {#if block.type === 'text'}
          <textarea
            class="input block-textarea"
            value={block.text}
            placeholder="輸入文字…"
            rows="1"
            oninput={(event) => updateText(index, event)}
          ></textarea>
        {:else if block.type === 'inline_math' || block.type === 'display_math'}
          <div class="math-block">
            <MathInput
              value={block.latex}
              placeholder="輸入 LaTeX 公式…"
              onValueChange={(latex) => updateMath(index, latex)}
            />
            <label class="math-mode">
              <select class="select math-mode-select" value={block.type} onchange={(event) => changeMathType(index, event)}>
                <option value="inline_math">行內公式</option>
                <option value="display_math">獨立公式</option>
              </select>
            </label>
            {#if block.latex}
              <span class="math-preview">
                <MathRenderer content={{ version: 1, blocks: [block] }} />
              </span>
            {/if}
          </div>
        {:else if block.type === 'image'}
          <div class="image-block">
            <AssetImage assetId={block.assetId} alt={block.alt} />
            <span class="muted">{block.alt || '圖片'}</span>
          </div>
        {/if}
      </div>
    </div>
  {/each}

  <div class="block-actions">
    <button class="btn btn-sm" onclick={() => addBlock('text')}>
      <AppIcon name="plus" size={12} /> 文字
    </button>
    <button class="btn btn-sm" onclick={() => addBlock('display_math')}>
      <AppIcon name="plus" size={12} /> 公式
    </button>
  </div>
</div>

<style>
  .content-editor {
    display: flex;
    flex-direction: column;
    gap: 8px;
  }

  .content-empty {
    padding: 10px 12px;
    border: 1px dashed var(--line-strong);
    border-radius: var(--radius-sm);
    font-size: 12.5px;
  }

  .block-row {
    display: flex;
    gap: 8px;
    align-items: flex-start;
    padding: 8px;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--surface-2);
  }

  .block-controls {
    display: flex;
    align-items: center;
    gap: 2px;
    padding-top: 2px;
  }

  .block-type {
    width: 20px;
    height: 20px;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    border-radius: 4px;
    background: var(--surface-3);
    color: var(--ink-2);
    font-size: 11px;
    font-weight: 700;
  }

  .icon-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 22px;
    height: 22px;
    border: none;
    border-radius: 4px;
    background: transparent;
    color: var(--ink-3);
    cursor: pointer;
  }

  .icon-btn:hover:not(:disabled) {
    background: var(--surface-3);
    color: var(--ink);
  }

  .icon-btn:disabled {
    opacity: 0.35;
    cursor: default;
  }

  .icon-danger:hover {
    background: var(--danger-soft);
    color: var(--danger);
  }

  .block-body {
    flex: 1;
    min-width: 0;
  }

  .block-textarea {
    field-sizing: content;
    min-height: 30px;
    max-height: 240px;
    font-size: 13.5px;
  }

  .math-block {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .math-mode {
    display: flex;
  }

  .math-mode-select {
    width: 120px;
    min-height: 26px;
    font-size: 12px;
    padding: 2px 6px;
  }

  .math-preview {
    padding: 4px 8px;
    border-radius: var(--radius-sm);
    background: var(--surface);
    border: 1px solid var(--line);
    font-size: 14px;
  }

  .image-block {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .image-block :global(img) {
    max-height: 80px;
    max-width: 160px;
    border-radius: 4px;
  }

  .block-actions {
    display: flex;
    gap: 6px;
    align-items: center;
  }

  .compact .block-row {
    padding: 6px;
  }

  .compact .block-type {
    display: none;
  }
</style>
