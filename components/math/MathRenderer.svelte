<script lang="ts">
  import AppIcon from '@/components/ui/AppIcon.svelte'
  import AssetImage from '@/components/math/AssetImage.svelte'
  import type { RichContent } from '@/shared/content'
  import { renderLatexToHtml } from '@/shared/math/render'
  import type { MathRenderResult } from '@/shared/math/render'

  let {
    content,
    inline = false,
    class: className,
  }: { content: RichContent; inline?: boolean; class?: string } = $props()

  type RenderedBlock =
    | { kind: 'text'; text: string }
    | { kind: 'math'; display: boolean; result: MathRenderResult }
    | { kind: 'image'; assetId: string; alt: string }

  const renderedBlocks = $derived<RenderedBlock[]>(
    content.blocks.map((block) => {
      switch (block.type) {
        case 'text':
          return { kind: 'text', text: block.text }
        case 'inline_math':
          return { kind: 'math', display: false, result: renderLatexToHtml(block.latex, false) }
        case 'display_math':
          return { kind: 'math', display: true, result: renderLatexToHtml(block.latex, !inline) }
        case 'image':
          return { kind: 'image', assetId: block.assetId, alt: block.alt }
      }
    }),
  )
</script>

<svelte:element
  this={inline ? 'span' : 'div'}
  class="math-content {inline ? 'math-content-inline' : ''} {className ?? ''}"
>
  {#each renderedBlocks as block, index (index)}
    {#if block.kind === 'text'}
      <span class="math-text">{block.text}</span>
    {:else if block.kind === 'math' && block.result.ok && block.display && !inline}
      <!-- eslint-disable-next-line svelte/no-at-html-tags -- KaTeX output rendered with trust: false -->
      {@html block.result.html}
    {:else if block.kind === 'math' && block.result.ok}
      <span class="math-inline {block.display ? 'math-display-inline' : ''}">
        <!-- eslint-disable-next-line svelte/no-at-html-tags -- KaTeX output rendered with trust: false -->
        {@html block.result.html}
      </span>
    {:else if block.kind === 'math' && !block.result.ok}
      <span class="math-error-inline" role="note">
        <AppIcon name="alert" size={12} />
        <span class="math-error-message">{block.result.error}</span>
        <code class="math-error-latex" title={block.result.source}>{block.result.source}</code>
      </span>
    {:else if block.kind === 'image'}
      <AssetImage assetId={block.assetId} alt={block.alt} class="math-image" />
    {/if}
  {/each}
</svelte:element>

<style>
  .math-content {
    min-width: 0;
    max-width: 100%;
    overflow-wrap: anywhere;
  }

  .math-content-inline {
    display: inline;
  }

  .math-text {
    white-space: pre-wrap;
  }

  .math-display {
    max-width: 100%;
    margin: 4px 0;
    overflow-x: auto;
    overflow-y: hidden;
  }

  .math-inline {
    display: inline-block;
    max-width: 100%;
    overflow-x: auto;
    overflow-y: hidden;
    vertical-align: bottom;
  }

  .math-display-inline {
    margin: 0;
  }

  .math-inline :global(.katex-display) {
    margin: 4px 0;
    text-align: left;
  }

  .math-error-inline {
    display: inline-flex;
    align-items: baseline;
    gap: 5px;
    max-width: 100%;
    margin: 2px 0;
    padding: 2px 8px;
    border: 1px solid var(--danger-line);
    border-radius: var(--radius-sm);
    background: var(--danger-soft);
    color: var(--danger);
    font-size: 12px;
    vertical-align: bottom;
  }

  .math-error-message {
    font-weight: 600;
    white-space: nowrap;
  }

  .math-error-latex {
    overflow: hidden;
    font-family: var(--font-mono);
    font-size: 11.5px;
    text-overflow: ellipsis;
    white-space: nowrap;
    opacity: 0.85;
  }

  .math-image {
    max-width: 100%;
    vertical-align: middle;
  }
</style>
