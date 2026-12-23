<script lang="ts">
  import { onDestroy, onMount } from 'svelte'
  import { MathfieldElement } from 'mathlive'
  import { retainMathKeyboard, showKeyboard } from '@/lib/math-keyboard'

  if (typeof window !== 'undefined' && !customElements.get('math-field')) {
    customElements.define('math-field', MathfieldElement)
  }

  let {
    value = $bindable(''),
    placeholder = '輸入數學公式…',
    minHeight = 34,
    onValueChange,
  }: {
    value?: string
    placeholder?: string
    minHeight?: number
    onValueChange?: (value: string) => void
  } = $props()

  let field = $state<MathfieldElement | null>(null)
  const releaseKeyboard = retainMathKeyboard()

  function handleInput(): void {
    value = field?.value ?? ''
    onValueChange?.(value)
  }

  onMount(() => {
    if (!field) return
    field.value = value
    field.smartFence = true
    field.mathVirtualKeyboardPolicy = 'manual'
  })

  onDestroy(releaseKeyboard)

  $effect(() => {
    const next = value
    if (field && field.value !== next) field.value = next
  })
</script>

<math-field
  bind:this={field}
  class="math-input"
  style="min-height: {minHeight}px"
  aria-label={placeholder}
  oninput={handleInput}
  onfocus={() => showKeyboard()}
></math-field>

<style>
  .math-input {
    display: block;
    width: 100%;
    padding: 4px 8px;
    border: 1px solid var(--line-strong);
    border-radius: var(--radius-sm);
    background: var(--surface);
    font-size: 15px;
  }

  .math-input:focus-within {
    border-color: var(--accent);
    box-shadow: 0 0 0 3px var(--accent-soft);
  }
</style>
