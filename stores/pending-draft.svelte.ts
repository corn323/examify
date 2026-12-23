import type { RichContent } from '@/shared/content'

let pendingStem: RichContent | null = null

export function setPendingStem(content: RichContent): void {
  pendingStem = content
}

export function takePendingStem(): RichContent | null {
  const content = pendingStem
  pendingStem = null
  return content
}
