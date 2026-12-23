export type ToastKind = 'info' | 'success' | 'error' | 'warning'

export interface ToastItem {
  id: number
  kind: ToastKind
  message: string
  details?: string
}

let items = $state<ToastItem[]>([])
let nextId = 1

function push(kind: ToastKind, message: string, details?: string): void {
  const id = nextId++
  items = [...items, { id, kind, message, details }]
  const timeout = kind === 'error' ? 6000 : 3200
  setTimeout(() => dismiss(id), timeout)
}

export function dismiss(id: number): void {
  items = items.filter((item) => item.id !== id)
}

export const toast = {
  get items(): ToastItem[] {
    return items
  },
  dismiss,
  info: (message: string) => push('info', message),
  success: (message: string) => push('success', message),
  error: (message: string, details?: string) => push('error', message, details),
  warning: (message: string) => push('warning', message),
}
