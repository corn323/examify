export interface ConfirmOptions {
  title: string
  message: string
  confirmLabel?: string
  cancelLabel?: string
  danger?: boolean
}

interface ConfirmState extends ConfirmOptions {
  open: boolean
  resolve: ((value: boolean) => void) | null
}

let state = $state<ConfirmState>({
  open: false,
  title: '',
  message: '',
  resolve: null,
})

export async function confirm(options: ConfirmOptions): Promise<boolean> {
  if (state.resolve) state.resolve(false)
  return await new Promise<boolean>((resolve) => {
    state = { ...state, ...options, open: true, resolve }
  })
}

export function confirmState(): ConfirmState {
  return state
}

export function settleConfirm(value: boolean): void {
  const resolver = state.resolve
  state = { ...state, open: false, resolve: null }
  resolver?.(value)
}
