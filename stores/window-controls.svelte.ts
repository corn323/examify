import { onMount } from 'svelte'

/**
 * Window controls for the custom title bar. The API is only present inside the
 * desktop shell; in a plain browser preview everything degrades to no-ops.
 */
export function useWindowControls() {
  const api = typeof window !== 'undefined' ? window.api : undefined
  const platform = api?.platform ?? 'browser'
  const isDesktop = Boolean(api)
  const isMac = platform === 'darwin'
  let isMaximized = $state(false)
  let unsubscribe: (() => void) | null = null

  async function refresh(): Promise<void> {
    if (!api) return
    const result = await api.invoke('window:is-maximized', undefined)
    if (result.ok) isMaximized = result.data
  }

  async function minimize(): Promise<void> {
    await api?.invoke('window:minimize', undefined)
  }

  async function toggleMaximize(): Promise<void> {
    if (!api) return
    const result = await api.invoke('window:toggle-maximize', undefined)
    if (result.ok) isMaximized = result.data
  }

  async function closeWindow(): Promise<void> {
    await api?.invoke('window:close', undefined)
  }

  onMount(() => {
    if (!api) return
    void refresh()
    unsubscribe = api.on('window:maximized', (value) => {
      isMaximized = value
    })
    return () => {
      unsubscribe?.()
      unsubscribe = null
    }
  })

  return {
    get isDesktop() {
      return isDesktop
    },
    get isMac() {
      return isMac
    },
    get platform() {
      return platform
    },
    get isMaximized() {
      return isMaximized
    },
    minimize,
    toggleMaximize,
    closeWindow,
  }
}
