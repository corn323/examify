import type { IpcApi, IpcChannel, IpcInput, IpcOutput } from '@/shared/ipc'
import type { AppError } from '@/shared/result'

export class ApiError extends Error {
  readonly code: string
  readonly details?: string

  constructor(error: AppError) {
    super(error.message)
    this.name = 'ApiError'
    this.code = error.code
    if (error.details) this.details = error.details
  }
}

function requireApi(): IpcApi {
  const api = window.api
  if (!api) throw new ApiError({ code: 'NO_BRIDGE', message: '此功能僅能在桌面應用程式中使用' })
  return api
}

export async function invoke<K extends IpcChannel>(channel: K, input: IpcInput<K>): Promise<IpcOutput<K>> {
  const result = await requireApi().invoke(channel, input)
  if (!result.ok) throw new ApiError(result.error)
  return result.data
}

export async function tryInvoke<K extends IpcChannel>(channel: K, input: IpcInput<K>): Promise<IpcOutput<K> | null> {
  try {
    return await invoke(channel, input)
  } catch {
    return null
  }
}

export const on: IpcApi['on'] = (event, listener) => requireApi().on(event, listener)

export function errorMessage(error: unknown): string {
  if (error instanceof ApiError) return error.details ? `${error.message}（${error.details}）` : error.message
  if (error instanceof Error) return error.message
  return String(error)
}
