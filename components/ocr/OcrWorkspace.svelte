<script lang="ts">
  import { onMount, tick } from 'svelte'
  import * as pdfjsLib from 'pdfjs-dist'
  import workerUrl from 'pdfjs-dist/build/pdf.worker.min.mjs?url'
  import AppIcon from '@/components/ui/AppIcon.svelte'
  import MathRenderer from '@/components/math/MathRenderer.svelte'
  import { errorMessage, invoke, on, tryInvoke } from '@/lib/api'
  import { toast } from '@/stores/toast.svelte'
  import type { OcrProgressEvent } from '@/shared/entities'

  pdfjsLib.GlobalWorkerOptions.workerSrc = workerUrl

  let {
    insertMode = false,
    onInsert,
    onCreateQuestion,
  }: {
    insertMode?: boolean
    onInsert?: (latex: string) => void
    onCreateQuestion?: (latex: string) => void
  } = $props()

  let stage = $state<HTMLDivElement | null>(null)
  let canvas = $state<HTMLCanvasElement | null>(null)
  let source = $state<HTMLCanvasElement | null>(null)
  let displayWidth = $state(0)
  let displayHeight = $state(0)
  let displayScale = $state(1)

  interface Selection {
    x: number
    y: number
    width: number
    height: number
  }
  let selection = $state<Selection | null>(null)

  let resultLatex = $state('')
  let recognizing = $state(false)
  let progressPercent = $state(0)
  let progressLabel = $state('')
  let errorText = $state('')
  let lastElapsed = $state<number | null>(null)
  let currentTaskId = $state<string | null>(null)

  let pdfDocument = $state<pdfjsLib.PDFDocumentProxy | null>(null)
  let pdfPage = $state(1)
  let pdfPageCount = $state(0)

  function setSource(next: HTMLCanvasElement): void {
    source = next
    selection = null
    void tick().then(() => {
      layoutCanvas()
      resetSelection()
    })
  }

  function layoutCanvas(): void {
    const target = canvas
    const image = source
    if (!target || !image) return
    target.width = image.width
    target.height = image.height
    const context = target.getContext('2d')
    context?.drawImage(image, 0, 0)
    const maxWidth = stage?.clientWidth ? stage.clientWidth - 2 : 640
    const maxHeight = 420
    const scale = Math.min(1, maxWidth / image.width, maxHeight / image.height)
    displayScale = scale
    displayWidth = Math.round(image.width * scale)
    displayHeight = Math.round(image.height * scale)
    target.style.width = `${displayWidth}px`
    target.style.height = `${displayHeight}px`
  }

  function resetSelection(): void {
    selection = { x: 0, y: 0, width: displayWidth, height: displayHeight }
  }

  async function importImage(): Promise<void> {
    const payload = await tryInvoke('files:open-image', undefined)
    if (!payload) return
    const blob = new Blob([payload.data as BlobPart], { type: payload.mimeType })
    const bitmap = await createImageBitmap(blob)
    const next = document.createElement('canvas')
    next.width = bitmap.width
    next.height = bitmap.height
    next.getContext('2d')?.drawImage(bitmap, 0, 0)
    bitmap.close()
    setSource(next)
  }

  async function importPdf(): Promise<void> {
    const payload = await tryInvoke('files:open-pdf', undefined)
    if (!payload) return
    const pdfDoc = await pdfjsLib.getDocument({ data: new Uint8Array(payload.data) }).promise
    pdfDocument = pdfDoc
    pdfPageCount = pdfDoc.numPages
    await renderPdfPage(1)
  }

  async function renderPdfPage(pageNumber: number): Promise<void> {
    const pdfDoc = pdfDocument
    if (!pdfDoc) return
    const page = await pdfDoc.getPage(pageNumber)
    pdfPage = pageNumber
    const viewport = page.getViewport({ scale: 2 })
    const next = document.createElement('canvas')
    next.width = Math.floor(viewport.width)
    next.height = Math.floor(viewport.height)
    const context = next.getContext('2d')
    if (!context) return
    await page.render({ canvasContext: context, viewport, canvas: next }).promise
    setSource(next)
  }

  async function handlePaste(event: ClipboardEvent): Promise<void> {
    const items = event.clipboardData?.items
    if (!items) return
    for (const item of items) {
      if (item.type.startsWith('image/')) {
        event.preventDefault()
        const file = item.getAsFile()
        if (!file) continue
        const bitmap = await createImageBitmap(file)
        const next = document.createElement('canvas')
        next.width = bitmap.width
        next.height = bitmap.height
        next.getContext('2d')?.drawImage(bitmap, 0, 0)
        bitmap.close()
        setSource(next)
        return
      }
    }
  }

  function cropPixels(): { width: number; height: number; pixels: Uint8Array } | null {
    const image = source
    const selected = selection
    if (!image || !selected || selected.width < 4 || selected.height < 4) return null
    const scale = displayScale
    const sx = Math.round(selected.x / scale)
    const sy = Math.round(selected.y / scale)
    const sw = Math.max(1, Math.round(selected.width / scale))
    const sh = Math.max(1, Math.round(selected.height / scale))
    const next = document.createElement('canvas')
    next.width = sw
    next.height = sh
    const context = next.getContext('2d', { willReadFrequently: true })
    if (!context) return null
    context.drawImage(image, sx, sy, sw, sh, 0, 0, sw, sh)
    const data = context.getImageData(0, 0, sw, sh)
    return { width: sw, height: sh, pixels: new Uint8Array(data.data.buffer) }
  }

  async function recognize(): Promise<void> {
    const crop = cropPixels()
    if (!crop) {
      toast.warning('請先選取要辨識的區域')
      return
    }
    const taskId = crypto.randomUUID()
    currentTaskId = taskId
    recognizing = true
    errorText = ''
    progressPercent = 0
    progressLabel = '準備中…'
    resultLatex = ''

    try {
      const result = await invoke('ocr:recognize', {
        taskId,
        width: crop.width,
        height: crop.height,
        pixels: crop.pixels,
      })
      resultLatex = result.latex
      lastElapsed = result.elapsedMs
    } catch (error) {
      errorText = errorMessage(error)
    } finally {
      recognizing = false
      currentTaskId = null
      progressPercent = 0
    }
  }

  function cancelRecognition(): void {
    const taskId = currentTaskId
    if (taskId) void tryInvoke('ocr:cancel', { taskId })
  }

  function onProgress(event: OcrProgressEvent): void {
    if (event.taskId !== currentTaskId) return
    switch (event.stage) {
      case 'preprocessing':
        progressLabel = '前處理圖片…'
        progressPercent = 4
        break
      case 'recognizing':
        progressLabel = `辨識中… ${event.step ?? 0}/${event.maxSteps ?? 0}`
        progressPercent = event.maxSteps ? Math.min(95, 5 + ((event.step ?? 0) / event.maxSteps) * 90) : 20
        break
      case 'cancelled':
        progressLabel = '已取消'
        break
      default:
        break
    }
  }

  async function copyLatex(): Promise<void> {
    await navigator.clipboard.writeText(resultLatex)
    toast.success('已複製 LaTeX')
  }

  async function insertResult(): Promise<void> {
    const latex = resultLatex.trim()
    if (!latex) return
    const crop = cropPixels()
    await tryInvoke('ocr:save-record', {
      latex,
      elapsedMs: lastElapsed ?? 0,
      image: crop ? { mimeType: 'image/png', data: await pixelsToPng(crop) } : null,
    })
    if (insertMode) onInsert?.(latex)
    else onCreateQuestion?.(latex)
  }

  async function pixelsToPng(crop: { width: number; height: number; pixels: Uint8Array }): Promise<Uint8Array> {
    const next = document.createElement('canvas')
    next.width = crop.width
    next.height = crop.height
    const context = next.getContext('2d')
    if (!context) return new Uint8Array()
    const imageData = new ImageData(new Uint8ClampedArray(crop.pixels), crop.width, crop.height)
    context.putImageData(imageData, 0, 0)
    const blob = await new Promise<Blob | null>((resolve) => next.toBlob(resolve, 'image/png'))
    if (!blob) return new Uint8Array()
    return new Uint8Array(await blob.arrayBuffer())
  }

  interface DragState {
    startX: number
    startY: number
  }
  let drag: DragState | null = null

  function clamp(value: number, min: number, max: number): number {
    return Math.max(min, Math.min(max, value))
  }

  function onMouseDown(event: MouseEvent): void {
    const rect = (event.currentTarget as HTMLElement).getBoundingClientRect()
    drag = {
      startX: clamp(event.clientX - rect.left, 0, displayWidth),
      startY: clamp(event.clientY - rect.top, 0, displayHeight),
    }
    selection = { x: drag.startX, y: drag.startY, width: 0, height: 0 }
  }

  function onMouseMove(event: MouseEvent): void {
    if (!drag || !selection) return
    const wrap = canvas
    if (!wrap) return
    const rect = wrap.getBoundingClientRect()
    const x = clamp(event.clientX - rect.left, 0, displayWidth)
    const y = clamp(event.clientY - rect.top, 0, displayHeight)
    selection = {
      x: Math.min(drag.startX, x),
      y: Math.min(drag.startY, y),
      width: Math.abs(x - drag.startX),
      height: Math.abs(y - drag.startY),
    }
  }

  function onMouseUp(): void {
    if (drag && selection && (selection.width < 6 || selection.height < 6)) {
      resetSelection()
    }
    drag = null
  }

  onMount(() => {
    const unsubscribeProgress = on('ocr:progress', onProgress)
    window.addEventListener('mousemove', onMouseMove)
    window.addEventListener('mouseup', onMouseUp)
    return () => {
      unsubscribeProgress()
      window.removeEventListener('mousemove', onMouseMove)
      window.removeEventListener('mouseup', onMouseUp)
    }
  })
</script>

<div class="ocr-workspace">
  <div class="ocr-toolbar">
    <button class="btn btn-sm" onclick={() => void importImage()}>
      <AppIcon name="image" size={13} /> 匯入圖片
    </button>
    <button class="btn btn-sm" onclick={() => void importPdf()}>
      <AppIcon name="file" size={13} /> 匯入 PDF
    </button>
    <span class="muted toolbar-hint">或直接貼上剪貼簿圖片（Ctrl+V）</span>
    {#if pdfPageCount > 1}
      <div class="row pdf-pager">
        <button class="btn btn-sm" disabled={pdfPage <= 1} onclick={() => void renderPdfPage(pdfPage - 1)}>
          <AppIcon name="chevron-left" size={12} />
        </button>
        <span class="muted">第 {pdfPage} / {pdfPageCount} 頁</span>
        <button class="btn btn-sm" disabled={pdfPage >= pdfPageCount} onclick={() => void renderPdfPage(pdfPage + 1)}>
          <AppIcon name="chevron-right" size={12} />
        </button>
      </div>
    {/if}
  </div>

  <div class="ocr-body">
    <div class="ocr-source">
      {#if !source}
        <div class="source-placeholder" role="presentation" onpaste={handlePaste}>
          <AppIcon name="scan" size={28} />
          <div class="source-placeholder-title">匯入圖片、PDF，或貼上剪貼簿內容</div>
          <div class="muted">支援 PNG、JPG、WebP、BMP、GIF 與 PDF</div>
        </div>
      {:else}
        <div bind:this={stage} class="source-stage" role="presentation" onpaste={handlePaste}>
          <div
            class="source-canvas-wrap"
            style="width: {displayWidth}px; height: {displayHeight}px"
            role="presentation"
            onmousedown={onMouseDown}
          >
            <canvas bind:this={canvas} class="source-canvas"></canvas>
            {#if selection}
              <div
                class="selection-box"
                style="left: {selection.x}px; top: {selection.y}px; width: {selection.width}px; height: {selection.height}px"
              >
                <span class="selection-size">
                  {Math.round(selection.width / displayScale)} × {Math.round(selection.height / displayScale)}
                </span>
              </div>
            {/if}
          </div>
          <div class="source-actions">
            <span class="muted">在圖片上拖曳以選取要辨識的公式區域</span>
            <button class="btn btn-sm btn-ghost" onclick={resetSelection}>重設選取</button>
          </div>
        </div>
      {/if}
    </div>

    <div class="ocr-result">
      <div class="result-head">
        <span class="field-label">辨識結果（LaTeX）</span>
        {#if resultLatex}
          <span class="badge badge-warning" title="本機模型不提供可信的信心分數，請人工核對">待人工確認</span>
        {/if}
        {#if lastElapsed !== null}
          <span class="badge">{(lastElapsed / 1000).toFixed(1)} 秒</span>
        {/if}
      </div>

      <textarea
        bind:value={resultLatex}
        class="textarea latex-area mono"
        rows="5"
        placeholder="辨識後的 LaTeX 會顯示在這裡，可直接編輯修正…"
        spellcheck="false"
      ></textarea>

      <div class="latex-preview">
        <div class="field-label">預覽</div>
        {#if resultLatex.trim()}
          <div class="latex-preview-body">
            <MathRenderer content={{ version: 1, blocks: [{ type: 'display_math', latex: resultLatex }] }} />
          </div>
        {:else}
          <div class="muted">尚無內容</div>
        {/if}
      </div>

      {#if recognizing}
        <div class="progress-block">
          <div class="progress-bar">
            <div class="progress-fill" style="width: {progressPercent}%"></div>
          </div>
          <div class="row">
            <span class="muted progress-label">{progressLabel}</span>
            <div class="spacer"></div>
            <button class="btn btn-sm btn-danger" onclick={cancelRecognition}>取消</button>
          </div>
        </div>
      {/if}

      {#if errorText}
        <div class="ocr-error">
          <AppIcon name="alert" size={14} />
          <span>{errorText}</span>
        </div>
      {/if}

      <div class="result-actions">
        <button class="btn" disabled={!resultLatex.trim()} onclick={() => void copyLatex()}>
          <AppIcon name="copy" size={13} /> 複製
        </button>
        {#if insertMode}
          <button class="btn btn-primary" disabled={!resultLatex.trim()} onclick={() => void insertResult()}>
            <AppIcon name="check" size={13} /> 插入題目
          </button>
        {:else}
          <button class="btn btn-primary" disabled={!resultLatex.trim()} onclick={() => void insertResult()}>
            <AppIcon name="plus" size={13} /> 建立題目
          </button>
        {/if}
        <div class="spacer"></div>
        <button class="btn btn-primary" disabled={!source || recognizing} onclick={() => void recognize()}>
          <AppIcon name="zap" size={13} /> {recognizing ? '辨識中…' : '開始辨識'}
        </button>
      </div>
    </div>
  </div>
</div>

<style>
  .ocr-workspace {
    display: flex;
    flex-direction: column;
    gap: 12px;
    min-height: 0;
  }

  .ocr-toolbar {
    display: flex;
    align-items: center;
    gap: 8px;
    flex-wrap: wrap;
  }

  .toolbar-hint {
    font-size: 12px;
  }

  .pdf-pager {
    gap: 6px;
  }

  .ocr-body {
    display: grid;
    grid-template-columns: minmax(0, 1.15fr) minmax(0, 1fr);
    gap: 16px;
    align-items: start;
  }

  @media (max-width: 1100px) {
    .ocr-body {
      grid-template-columns: 1fr;
    }
  }

  .ocr-source {
    border: 1px solid var(--line);
    border-radius: var(--radius);
    background: var(--surface);
    overflow: hidden;
  }

  .source-placeholder {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: 6px;
    min-height: 320px;
    padding: 24px;
    color: var(--ink-3);
    border: 1px dashed var(--line-strong);
    margin: 12px;
    border-radius: var(--radius-sm);
  }

  .source-placeholder-title {
    font-size: 13.5px;
    font-weight: 600;
    color: var(--ink-2);
  }

  .source-stage {
    padding: 12px;
  }

  .source-canvas-wrap {
    position: relative;
    margin: 0 auto;
    background: var(--canvas-bg);
    border: 1px solid var(--line);
    cursor: crosshair;
    overflow: hidden;
  }

  .source-canvas {
    display: block;
  }

  .selection-box {
    position: absolute;
    border: 2px dashed var(--accent);
    background: var(--accent-soft);
    pointer-events: none;
  }

  .selection-size {
    position: absolute;
    right: -1px;
    bottom: -22px;
    padding: 1px 6px;
    background: var(--accent);
    color: var(--accent-ink);
    font-size: 10.5px;
    border-radius: 0 0 4px 4px;
    white-space: nowrap;
  }

  .source-actions {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-top: 10px;
    font-size: 12px;
  }

  .ocr-result {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-width: 0;
  }

  .result-head {
    display: flex;
    align-items: center;
    gap: 8px;
  }

  .latex-area {
    font-size: 12.5px;
    min-height: 110px;
    background: var(--surface);
  }

  .latex-preview {
    display: flex;
    flex-direction: column;
    gap: 4px;
  }

  .latex-preview-body {
    min-height: 46px;
    padding: 8px 10px;
    border: 1px solid var(--line);
    border-radius: var(--radius-sm);
    background: var(--surface);
    overflow-x: auto;
  }

  .progress-block {
    display: flex;
    flex-direction: column;
    gap: 6px;
  }

  .progress-bar {
    height: 6px;
    border-radius: 999px;
    background: var(--surface-3);
    overflow: hidden;
  }

  .progress-fill {
    height: 100%;
    background: var(--accent);
    transition: width 0.15s ease;
  }

  .progress-label {
    font-size: 12px;
  }

  .ocr-error {
    display: flex;
    align-items: flex-start;
    gap: 6px;
    padding: 8px 10px;
    border-radius: var(--radius-sm);
    background: var(--danger-soft);
    color: var(--danger);
    font-size: 12.5px;
  }

  .result-actions {
    display: flex;
    align-items: center;
    gap: 8px;
  }
</style>
