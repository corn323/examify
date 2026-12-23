import { describe, expect, it } from 'vitest'
import {
  createHashRouter,
  decodeRouteParam,
  normalizePath,
  parseHash,
  type RouteDefinition,
  type RouterView,
} from '../lib/hash-router'

function page(name: string): { default: string } {
  return { default: name }
}

const routes: RouteDefinition<string>[] = [
  { pattern: '/', segments: [], load: async () => page('home') },
  { pattern: '/questions', segments: ['questions'], load: async () => page('questions') },
  { pattern: '/questions/new', segments: ['questions', 'new'], load: async () => page('questions-new') },
  { pattern: '/questions/:id', segments: ['questions', ':id'], load: async () => page('question-detail') },
]

function createFakeView(initialHash = '#/'): {
  view: RouterView
  entries: () => string[]
  states: () => unknown[]
  index: () => number
  flush: () => Promise<void>
} {
  const entries = [initialHash]
  const states: unknown[] = [null]
  let index = 0
  const listeners = new Set<() => void>()
  const pending: Array<() => void> = []
  const notify = (): void => {
    for (const listener of listeners) pending.push(listener)
  }

  const location = {
    get hash(): string {
      return entries[index] ?? ''
    },
    set hash(value: string) {
      if (value === entries[index]) return
      entries.splice(index + 1)
      states.splice(index + 1)
      entries.push(value)
      states.push(null)
      index = entries.length - 1
      notify()
    },
  }

  const history = {
    get state(): unknown {
      return states[index]
    },
    replaceState(data: unknown, _title: string, url?: string | null): void {
      states[index] = data
      if (url != null) entries[index] = url
    },
    pushState(data: unknown, _title: string, url?: string | null): void {
      entries.splice(index + 1)
      states.splice(index + 1)
      entries.push(url ?? entries[index] ?? '#/')
      states.push(data)
      index = entries.length - 1
    },
    go(delta: number): void {
      const next = index + delta
      if (delta === 0 || next < 0 || next >= entries.length) return
      index = next
      notify()
    },
    back(): void {
      if (index > 0) {
        index -= 1
        notify()
      }
    },
    forward(): void {
      if (index < entries.length - 1) {
        index += 1
        notify()
      }
    },
  }

  const view: RouterView = {
    location,
    history,
    addEventListener(type, listener) {
      if (type === 'hashchange') listeners.add(listener)
    },
  }

  async function flush(): Promise<void> {
    for (let round = 0; round < 20; round += 1) {
      while (pending.length > 0) {
        const listener = pending.shift()
        listener?.()
      }
      await new Promise((resolve) => setTimeout(resolve, 0))
      if (pending.length === 0) return
    }
  }

  return {
    view,
    entries: () => entries.slice(),
    states: () => states.slice(),
    index: () => index,
    flush,
  }
}

function createRouter(initialHash = '#/'): ReturnType<typeof createFakeView> & {
  router: ReturnType<typeof createHashRouter<string>>
} {
  const fake = createFakeView(initialHash)
  const router = createHashRouter<string>({
    routes,
    loadNotFound: async () => page('not-found'),
    view: fake.view,
  })
  return { router, ...fake }
}

describe('hash parsing', () => {
  it('keeps the path and never throws on malformed query escapes', () => {
    const parsed = parseHash('#/questions?bad=%ZZ&ok=1')
    expect(parsed.path).toBe('/questions')
    expect(parsed.query.get('ok')).toBe('1')
    expect(parsed.query.get('bad')).toBe('%ZZ')
  })

  it('normalizes empty, relative and trailing-slash paths', () => {
    expect(normalizePath('')).toBe('/')
    expect(normalizePath('questions')).toBe('/questions')
    expect(normalizePath('/questions/')).toBe('/questions')
    expect(normalizePath('/')).toBe('/')
  })

  it('reports malformed dynamic parameter escapes instead of throwing', () => {
    expect(decodeRouteParam('%E0%A4%A')).toBeNull()
    expect(decodeRouteParam('%E4%B8%AD')).toBe('中')
  })
})

describe('hash router navigation', () => {
  it('renders the not-found page for a malformed route parameter and keeps working afterwards', async () => {
    const { router, flush } = createRouter('#/questions/%E0%A4%A')
    router.start()
    await flush()
    expect(router.path).toBe('/questions/%E0%A4%A')
    expect(router.component).toBe('not-found')

    await router.navigate('/questions/42')
    await flush()
    expect(router.component).toBe('question-detail')
    expect(router.params.id).toBe('42')
  })

  it('decodes valid unicode parameters', async () => {
    const { router, flush } = createRouter()
    router.start()
    await flush()
    await router.navigate('/questions/%E4%B8%AD')
    await flush()
    expect(router.params.id).toBe('中')
    expect(router.component).toBe('question-detail')
  })

  it('a malformed query does not affect the page behind it', async () => {
    const { router, flush } = createRouter('#/questions?bad=%ZZ')
    router.start()
    await flush()
    expect(router.component).toBe('questions')
    expect(router.query.get('bad')).toBe('%ZZ')
  })

  it('keeps the page and history when the leave guard refuses a browser back', async () => {
    const { router, flush, entries, index } = createRouter()
    router.start()
    await flush()
    await router.navigate('/questions')
    await flush()
    await router.navigate('/questions/1')
    await flush()
    expect(entries()).toEqual(['#/', '#/questions', '#/questions/1'])
    expect(index()).toBe(2)

    const removeGuard = router.onLeave(() => false)
    router.back()
    await flush()

    expect(router.path).toBe('/questions/1')
    expect(router.component).toBe('question-detail')
    expect(entries()[index()]).toBe('#/questions/1')
    expect(entries().length).toBe(3)
    expect(index()).toBe(2)

    removeGuard()
    router.forward()
    await flush()
    expect(router.path).toBe('/questions/1')
    expect(router.component).toBe('question-detail')
  })

  it('keeps the back and forward stack usable after a refused back', async () => {
    const { router, flush, entries, index } = createRouter()
    router.start()
    await flush()
    await router.navigate('/questions')
    await flush()
    await router.navigate('/questions/1')
    await flush()

    let allow = false
    const removeGuard = router.onLeave(() => allow)
    router.back()
    await flush()
    expect(router.path).toBe('/questions/1')
    expect(index()).toBe(2)
    expect(entries()).toEqual(['#/', '#/questions', '#/questions/1'])

    // The second Back asks again; this time the user accepts.
    allow = true
    router.back()
    await flush()
    expect(router.path).toBe('/questions')
    expect(index()).toBe(1)

    router.forward()
    await flush()
    expect(router.path).toBe('/questions/1')
    expect(index()).toBe(2)
    removeGuard()
  })

  it('restores the position when a forward navigation is refused', async () => {
    const { router, flush, index } = createRouter()
    router.start()
    await flush()
    await router.navigate('/questions')
    await flush()
    await router.navigate('/questions/1')
    await flush()
    router.back()
    await flush()
    expect(router.path).toBe('/questions')
    expect(index()).toBe(1)

    let allow = false
    const removeGuard = router.onLeave(() => allow)
    router.forward()
    await flush()
    expect(router.path).toBe('/questions')
    expect(index()).toBe(1)

    allow = true
    router.forward()
    await flush()
    expect(router.path).toBe('/questions/1')
    expect(index()).toBe(2)
    removeGuard()
  })

  it('survives repeated refused backs without losing entries', async () => {
    const { router, flush, entries, index } = createRouter()
    router.start()
    await flush()
    await router.navigate('/questions')
    await flush()
    await router.navigate('/questions/1')
    await flush()

    const removeGuard = router.onLeave(() => false)
    router.back()
    await flush()
    router.back()
    await flush()
    expect(router.path).toBe('/questions/1')
    expect(index()).toBe(2)
    expect(entries()).toEqual(['#/', '#/questions', '#/questions/1'])

    removeGuard()
    router.back()
    await flush()
    expect(router.path).toBe('/questions')
    expect(index()).toBe(1)
  })

  it('treats a query-only change as staying on the same page', async () => {
    const { router, flush } = createRouter()
    router.start()
    await flush()
    await router.navigate('/questions')
    await flush()
    let asked = 0
    const removeGuard = router.onLeave(() => {
      asked += 1
      return false
    })
    const moved = await router.navigate('/questions', { search: 'x' })
    expect(moved).toBe(true)
    expect(asked).toBe(0)
    expect(router.query.get('search')).toBe('x')
    removeGuard()
  })

  it('treats a throwing guard as a refusal', async () => {
    const { router, flush } = createRouter()
    router.start()
    await flush()
    await router.navigate('/questions')
    await flush()
    const removeGuard = router.onLeave(() => {
      throw new Error('guard exploded')
    })
    const moved = await router.navigate('/questions/new')
    expect(moved).toBe(false)
    expect(router.path).toBe('/questions')
    removeGuard()
  })

  it('replace keeps the history length and renders the new page', async () => {
    const { router, flush, entries, index } = createRouter()
    router.start()
    await flush()
    const before = entries().length
    router.replace('/questions', { search: 'x' })
    await flush()
    expect(entries().length).toBe(before)
    expect(entries()[index()]).toBe('#/questions?search=x')
    expect(router.path).toBe('/questions')
    expect(router.component).toBe('questions')
  })

  it('lets the last of several rapid navigations win', async () => {
    const slowRoutes: RouteDefinition<string>[] = [
      { pattern: '/', segments: [], load: async () => page('home') },
      {
        pattern: '/slow',
        segments: ['slow'],
        load: () =>
          new Promise((resolve) => {
            setTimeout(() => resolve(page('slow')), 20)
          }),
      },
      { pattern: '/fast', segments: ['fast'], load: async () => page('fast') },
    ]
    const fake = createFakeView()
    const router = createHashRouter<string>({
      routes: slowRoutes,
      loadNotFound: async () => page('not-found'),
      view: fake.view,
    })
    router.start()
    await fake.flush()
    void router.navigate('/slow')
    await router.navigate('/fast')
    await new Promise((resolve) => setTimeout(resolve, 40))
    await fake.flush()
    expect(router.path).toBe('/fast')
    expect(router.component).toBe('fast')
  })

  it('shows the not-found page and returns to a real page', async () => {
    const { router, flush } = createRouter()
    router.start()
    await flush()
    await router.navigate('/this-route-does-not-exist')
    await flush()
    expect(router.component).toBe('not-found')
    await router.navigate('/')
    await flush()
    expect(router.component).toBe('home')
    expect(router.path).toBe('/')
  })
})
