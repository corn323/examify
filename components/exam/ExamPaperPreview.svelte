<script lang="ts">
  import { onDestroy, onMount } from 'svelte'
  import { SvelteMap } from 'svelte/reactivity'
  import PaperBlockView from '@/components/exam/PaperBlockView.svelte'
  import type { Exam, ExamSettings, PaperBlock } from '@/shared/exam'
  import { PAPER_DIMENSIONS_MM, buildPaperBlocks } from '@/shared/exam'

  let {
    exam,
    onPageBreaks,
  }: { exam: Exam; onPageBreaks?: (indices: number[]) => void } = $props()

  const MM_TO_PX = 96 / 25.4

  let root = $state<HTMLElement | null>(null)
  let heights = $state<Record<string, number>>({})
  let zoom = $state(1)
  const measureRefs = new SvelteMap<string, HTMLElement>()

  const settings = $derived<ExamSettings>(exam.settings)
  const blocks = $derived<PaperBlock[]>(buildPaperBlocks(exam))

  const pageMm = $derived.by(() => {
    const dims = PAPER_DIMENSIONS_MM[settings.page.size]
    const landscape = settings.page.orientation === 'landscape'
    return {
      width: landscape ? dims.height : dims.width,
      height: landscape ? dims.width : dims.height,
    }
  })

  const contentWidthMm = $derived(pageMm.width - settings.page.marginLeft - settings.page.marginRight)
  const usableHeightMm = $derived.by(() => {
    const headerReserve = settings.headerFooter.headerEnabled ? 6 : 0
    const footerReserve =
      settings.headerFooter.footerEnabled || settings.headerFooter.showPageNumber ? 6 : 0
    return pageMm.height - settings.page.marginTop - settings.page.marginBottom - headerReserve - footerReserve
  })

  const pageStyle = $derived(
    `width: ${pageMm.width}mm; height: ${pageMm.height}mm; ` +
      `padding-top: ${settings.page.marginTop}mm; padding-right: ${settings.page.marginRight}mm; ` +
      `padding-bottom: ${settings.page.marginBottom}mm; padding-left: ${settings.page.marginLeft}mm;`,
  )

  const measureStyle = $derived(`width: ${contentWidthMm}mm; font-family: ${settings.typography.fontFamily};`)

  const headerEnabled = $derived(
    settings.headerFooter.headerEnabled && Boolean(settings.headerFooter.headerText),
  )
  const footerEnabled = $derived(
    settings.headerFooter.footerEnabled || settings.headerFooter.showPageNumber,
  )

  const headerStyle = $derived(
    `top: ${Math.max(2, settings.page.marginTop / 2 - 2)}mm; left: ${settings.page.marginLeft}mm; right: ${settings.page.marginRight}mm;`,
  )

  const footerStyle = $derived(
    `bottom: ${Math.max(2, settings.page.marginBottom / 2 - 2)}mm; left: ${settings.page.marginLeft}mm; right: ${settings.page.marginRight}mm;`,
  )

  interface PreviewPage {
    blocks: PaperBlock[]
    overflow: boolean
  }

  const pages = $derived.by(() => {
    const usablePx = usableHeightMm * MM_TO_PX
    const result: PreviewPage[] = []
    let current: PaperBlock[] = []
    let used = 0
    let overflow = false

    const pushPage = () => {
      if (current.length === 0 && result.length > 0) return
      result.push({ blocks: current, overflow })
      current = []
      used = 0
      overflow = false
    }

    for (const block of blocks) {
      const height = heights[block.id]
      if (height === undefined) {
        current.push(block)
        continue
      }
      if (current.length > 0 && used + height > usablePx) pushPage()
      current.push(block)
      used += height
      if (height > usablePx) overflow = true
    }
    pushPage()
    return result
  })

  const pageBreaks = $derived.by(() => {
    const breaks: number[] = []
    pages.forEach((page, pageIndex) => {
      if (pageIndex === 0) return
      const first = page.blocks[0]
      if (first && first.kind === 'question') breaks.push(first.index)
    })
    return breaks
  })

  $effect(() => {
    onPageBreaks?.(pageBreaks)
  })

  function pageStyleFor(page: PreviewPage): string {
    if (!page.overflow) return pageStyle
    return `${pageStyle} height: auto; min-height: ${pageMm.height}mm;`
  }

  function measure(id: string) {
    return (node: HTMLElement) => {
      measureRefs.set(id, node)
      return () => {
        measureRefs.delete(id)
      }
    }
  }

  function measureAll(): void {
    const next: Record<string, number> = {}
    for (const block of blocks) {
      const element = measureRefs.get(block.id)
      if (element) next[block.id] = element.offsetHeight
    }
    heights = next
  }

  let frame = 0
  function scheduleLayout(): void {
    cancelAnimationFrame(frame)
    frame = requestAnimationFrame(() => {
      measureAll()
    })
  }

  // Re-measure whenever any part of the exam changes (the Vue version used a
  // deep watcher for the same reason).
  $effect(() => {
    JSON.stringify(exam)
    scheduleLayout()
  })

  onMount(() => {
    const resizeObserver = new ResizeObserver(() => {
      const width = root?.clientWidth ?? 800
      const pageWidthPx = pageMm.width * MM_TO_PX
      zoom = Math.min(1, (width - 24) / Math.max(1, pageWidthPx))
    })
    if (root) resizeObserver.observe(root)
    void (async () => {
      try {
        await document.fonts.ready
      } catch {
        // fonts API unavailable; measure with fallback fonts
      }
      scheduleLayout()
    })()
    return () => {
      cancelAnimationFrame(frame)
      resizeObserver.disconnect()
    }
  })

  onDestroy(() => cancelAnimationFrame(frame))
</script>

<div bind:this={root} class="preview-root">
  <div class="preview-pages" style="zoom: {zoom}">
    {#each pages as page, pageIndex (pageIndex)}
      <div
        class="preview-page {page.overflow ? 'preview-page-overflow' : ''}"
        style="{pageStyleFor(page)} font-family: {settings.typography.fontFamily};"
      >
        {#if headerEnabled}
          <div class="page-header-text" style={headerStyle}>{settings.headerFooter.headerText}</div>
        {/if}
        <div
          class="page-content {page.overflow ? 'page-content-overflow' : ''}"
          style={page.overflow ? '' : `height: ${usableHeightMm}mm`}
        >
          {#each page.blocks as block (block.id)}
            <PaperBlockView {block} {exam} {settings} />
          {/each}
          {#if page.overflow}
            <div class="page-overflow-note">內容超過單頁高度，已完整顯示</div>
          {/if}
        </div>
        {#if footerEnabled}
          <div class="page-footer-text" style={footerStyle}>
            <span>{settings.headerFooter.footerText}</span>
            {#if settings.headerFooter.showPageNumber}
              <span>第 {pageIndex + 1} 頁 / 共 {pages.length} 頁</span>
            {/if}
          </div>
        {/if}
      </div>
    {/each}
    {#if pages.length === 0}
      <div class="preview-empty">尚無內容</div>
    {/if}
  </div>

  <div class="measure-container" aria-hidden="true" style={measureStyle}>
    {#each blocks as block (block.id)}
      <div class="measure-block" {@attach measure(block.id)}>
        <PaperBlockView {block} {exam} {settings} />
      </div>
    {/each}
  </div>
</div>

<style>
  .preview-root {
    width: 100%;
    height: 100%;
    overflow: auto;
    padding: 8px 4px 24px;
  }

  .preview-pages {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: 16px;
  }

  .preview-page {
    position: relative;
    box-sizing: border-box;
    background: var(--paper-bg);
    color: var(--paper-ink);
    color-scheme: light;
    box-shadow: var(--paper-shadow);
    border: 1px solid var(--paper-line);
    font-family: inherit;
  }

  .page-content {
    width: 100%;
    height: 100%;
    overflow: hidden;
  }

  .page-content-overflow {
    height: auto;
    overflow: visible;
  }

  .page-overflow-note {
    margin-top: 2mm;
    padding: 1mm 2mm;
    border: 0.5pt dashed var(--paper-overflow-border);
    border-radius: 1mm;
    background: var(--paper-overflow-bg);
    color: var(--paper-overflow-ink);
    font-size: 8pt;
  }

  .page-header-text {
    position: absolute;
    font-size: 8pt;
    color: var(--paper-header-ink);
    text-align: right;
    border-bottom: 0.4pt solid var(--paper-line);
    padding-bottom: 0.5mm;
  }

  .page-footer-text {
    position: absolute;
    display: flex;
    justify-content: space-between;
    font-size: 8pt;
    color: var(--paper-header-ink);
    border-top: 0.4pt solid var(--paper-line);
    padding-top: 0.5mm;
  }

  .measure-container {
    position: absolute;
    left: -10000px;
    top: 0;
    visibility: hidden;
    pointer-events: none;
  }

  .measure-block {
    width: 100%;
  }

  .preview-empty {
    padding: 40px;
    color: var(--ink-3);
  }
</style>
