import { tryInvoke } from '@/lib/api'

export type AppTheme = 'dark' | 'light'

const STORAGE_KEY = 'app_theme'

let theme = $state<AppTheme>(initialTheme())
let initialized = false

function initialTheme(): AppTheme {
  if (typeof document !== 'undefined' && document.documentElement.dataset.theme === 'light') return 'light'
  return 'dark'
}

function apply(value: AppTheme): void {
  theme = value
  if (typeof document === 'undefined') return
  document.documentElement.dataset.theme = value
  try {
    window.localStorage.setItem(STORAGE_KEY, value)
  } catch {
    // Only used to avoid a theme flash on the next launch.
  }
}

async function persist(value: AppTheme): Promise<void> {
  apply(value)
  await tryInvoke('settings:set', { key: STORAGE_KEY, value })
}

export function currentTheme(): AppTheme {
  return theme
}

export async function initTheme(): Promise<void> {
  if (initialized) return
  initialized = true
  const saved = await tryInvoke('settings:get', { key: STORAGE_KEY })
  if (saved === 'light' || saved === 'dark') {
    if (saved !== theme) apply(saved)
  } else {
    try {
      window.localStorage.setItem(STORAGE_KEY, theme)
    } catch {
      // Ignore storage failures.
    }
  }
}

export async function setTheme(next: AppTheme): Promise<void> {
  await persist(next)
}

export async function toggleTheme(): Promise<void> {
  await persist(theme === 'dark' ? 'light' : 'dark')
}
