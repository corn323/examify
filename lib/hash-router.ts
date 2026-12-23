export interface RouteLoader<TComponent> {
  (): Promise<{ default: TComponent }>
}

export interface RouteDefinition<TComponent> {
  pattern: string
  segments: string[]
  load: RouteLoader<TComponent>
}

export interface RouterView {
  location: { hash: string }
  history: {
    readonly state: unknown
    replaceState(data: unknown, title: string, url?: string | null): void
    pushState(data: unknown, title: string, url?: string | null): void
    go(delta: number): void
    back(): void
    forward(): void
  }
  addEventListener(type: 'hashchange', listener: () => void): void
}

export interface RouteLocation<TComponent> {
  path: string
  params: Record<string, string>
  query: URLSearchParams
  component: TComponent | null
}

export type LeaveGuard = () => boolean | Promise<boolean>

export interface HashRouterOptions<TComponent> {
  routes: RouteDefinition<TComponent>[]
  loadNotFound: RouteLoader<TComponent>
  view: RouterView
  onChange?: (location: RouteLocation<TComponent>) => void
}

export interface HashRouter<TComponent> {
  readonly path: string
  readonly params: Record<string, string>
  readonly query: URLSearchParams
  readonly component: TComponent | null
  start(): void
  navigate(path: string, query?: Record<string, string | number | null | undefined> | URLSearchParams): Promise<boolean>
  replace(path: string, query?: Record<string, string | number | null | undefined> | URLSearchParams): void
  back(): void
  forward(): void
  onLeave(guard: LeaveGuard): () => void
}

export function normalizePath(path: string): string {
  if (!path) return '/'
  const withSlash = path.startsWith('/') ? path : `/${path}`
  return withSlash.length > 1 && withSlash.endsWith('/') ? withSlash.slice(0, -1) : withSlash
}

export function parseHash(hash: string): { path: string; query: URLSearchParams } {
  const raw = hash.replace(/^#/, '')
  const separator = raw.indexOf('?')
  const path = normalizePath(separator === -1 ? raw : raw.slice(0, separator))
  let query: URLSearchParams
  try {
    query = new URLSearchParams(separator === -1 ? '' : raw.slice(separator + 1))
  } catch {
    // A malformed query must never stop the page behind it from rendering.
    query = new URLSearchParams()
  }
  return { path, query }
}

/** Decodes one dynamic path segment; `null` marks a malformed escape. */
export function decodeRouteParam(value: string): string | null {
  try {
    return decodeURIComponent(value)
  } catch {
    return null
  }
}

function queryFrom(
  query: Record<string, string | number | null | undefined> | URLSearchParams | undefined,
): URLSearchParams {
  if (!query) return new URLSearchParams()
  if (query instanceof URLSearchParams) return query
  const params = new URLSearchParams()
  for (const [key, value] of Object.entries(query)) {
    if (value !== null && value !== undefined && value !== '') params.set(key, String(value))
  }
  return params
}

function hashFor(path: string, query: URLSearchParams): string {
  const search = query.toString()
  return `#${normalizePath(path)}${search ? `?${search}` : ''}`
}

/**
 * Position of an entry in the history stack, stored in `history.state`.
 * Without it a refused Back could only rewrite the entry it landed on, which
 * erases the page the user came from.
 */
const HISTORY_INDEX_KEY = 'examifyRouterIndex'

function readHistoryIndex(state: unknown): number | null {
  if (typeof state !== 'object' || state === null) return null
  const value = (state as Record<string, unknown>)[HISTORY_INDEX_KEY]
  return typeof value === 'number' && Number.isInteger(value) ? value : null
}

function historyState(index: number): Record<string, number> {
  return { [HISTORY_INDEX_KEY]: index }
}

export function createHashRouter<TComponent>(options: HashRouterOptions<TComponent>): HashRouter<TComponent> {
  const { routes, loadNotFound, view } = options

  let location: RouteLocation<TComponent> = {
    path: '/',
    params: {},
    query: new URLSearchParams(),
    component: null,
  }
  let currentPath = '/'
  let historyIndex = 0
  let activeGuard: LeaveGuard | null = null
  let resolveToken = 0
  let guardToken = 0
  let started = false
  let queue: Promise<void> = Promise.resolve()

  const notify = (): void => {
    options.onChange?.(location)
  }

  function matchRoute(path: string): { route: RouteDefinition<TComponent>; params: Record<string, string> } | null {
    const parts = path === '/' ? [] : path.slice(1).split('/')
    for (const route of routes) {
      if (route.segments.length !== parts.length) continue
      const params: Record<string, string> = {}
      let matched = true
      for (let index = 0; index < route.segments.length; index += 1) {
        const pattern = route.segments[index] ?? ''
        const value = parts[index] ?? ''
        if (pattern.startsWith(':')) {
          if (!value) {
            matched = false
            break
          }
          const decoded = decodeRouteParam(value)
          if (decoded === null) {
            // A malformed escape cannot address a real record: treat it as
            // an unknown route instead of throwing out of the router.
            matched = false
            break
          }
          params[pattern.slice(1)] = decoded
        } else if (pattern !== value) {
          matched = false
          break
        }
      }
      if (matched) return { route, params }
    }
    return null
  }

  async function resolve(path: string, query: URLSearchParams): Promise<void> {
    const token = ++resolveToken
    const match = matchRoute(path)
    let component: TComponent | null = null
    try {
      component = (await (match ? match.route.load() : loadNotFound())).default
    } catch {
      // A failed chunk import must not take the whole router down: fall back
      // to the not-found page, and to an empty shell if even that fails.
      try {
        component = (await loadNotFound()).default
      } catch {
        // Keep the empty shell; there is nothing left to render.
      }
    }
    if (token !== resolveToken) return
    location = {
      path,
      params: match?.params ?? {},
      query,
      component,
    }
    notify()
  }

  async function canLeave(): Promise<boolean> {
    if (!activeGuard) return true
    const token = ++guardToken
    let allowed: boolean
    try {
      allowed = await activeGuard()
    } catch {
      // A broken guard must not silently discard unsaved work.
      allowed = false
    }
    if (token !== guardToken) return false
    return allowed
  }

  async function handleHashChange(): Promise<void> {
    const target = parseHash(view.location.hash)
    const previous = currentPath
    const previousQuery = location.query
    const targetIndex = readHistoryIndex(view.history.state)
    if (target.path !== previous && activeGuard) {
      const requestedHash = view.location.hash
      const allowed = await canLeave()
      if (!allowed) {
        // Restore the position only if the URL still points at the denied
        // target: a newer navigation may have changed it while the guard was
        // pending.
        if (view.location.hash === requestedHash) {
          if (targetIndex !== null) {
            // Step back to the entry we were on. The entries in between stay
            // intact, so Back and Forward keep working afterwards.
            const delta = historyIndex - targetIndex
            if (delta !== 0) view.history.go(delta)
          } else {
            // An entry created outside the router: rewrite its URL rather
            // than losing the page the user is still on.
            view.history.replaceState(
              historyState(historyIndex),
              '',
              hashFor(previous, previousQuery),
            )
          }
        }
        return
      }
    }
    if (targetIndex !== null) {
      historyIndex = targetIndex
    } else {
      // Tag an entry the router did not create and treat it as the newest.
      historyIndex += 1
      view.history.replaceState(historyState(historyIndex), '', view.location.hash)
    }
    currentPath = target.path
    await resolve(target.path, target.query)
  }

  function start(): void {
    if (started) return
    started = true
    const tagged = readHistoryIndex(view.history.state)
    if (tagged !== null) {
      historyIndex = tagged
      if (!view.location.hash) {
        view.history.replaceState(view.history.state, '', '#/')
      }
    } else {
      const current = view.history.state
      const base = typeof current === 'object' && current !== null ? current : {}
      view.history.replaceState(
        { ...base, ...historyState(historyIndex) },
        '',
        view.location.hash || '#/',
      )
    }
    const initial = parseHash(view.location.hash)
    currentPath = initial.path
    view.addEventListener('hashchange', () => {
      const run = (): Promise<void> =>
        handleHashChange().catch((error: unknown) => {
          console.error('[router] navigation failed', error)
        })
      queue = queue.then(run, run)
    })
    void resolve(initial.path, initial.query)
  }

  async function navigate(
    path: string,
    query?: Record<string, string | number | null | undefined> | URLSearchParams,
  ): Promise<boolean> {
    const targetPath = normalizePath(path)
    const targetQuery = queryFrom(query)
    const targetHash = hashFor(targetPath, targetQuery)
    if (targetHash === view.location.hash) {
      await resolve(targetPath, targetQuery)
      return true
    }
    if (targetPath !== currentPath && activeGuard) {
      const allowed = await canLeave()
      if (!allowed) return false
    }
    // Push directly: relying on the hash assignment would leave the new
    // entry untagged and make a later refused Back overwrite it.
    currentPath = targetPath
    historyIndex += 1
    view.history.pushState(historyState(historyIndex), '', targetHash)
    await resolve(targetPath, targetQuery)
    return true
  }

  function replace(
    path: string,
    query?: Record<string, string | number | null | undefined> | URLSearchParams,
  ): void {
    const targetPath = normalizePath(path)
    const targetQuery = queryFrom(query)
    view.history.replaceState(
      historyState(historyIndex),
      '',
      hashFor(targetPath, targetQuery),
    )
    currentPath = targetPath
    void resolve(targetPath, targetQuery)
  }

  return {
    get path(): string {
      return location.path
    },
    get params(): Record<string, string> {
      return location.params
    },
    get query(): URLSearchParams {
      return location.query
    },
    get component(): TComponent | null {
      return location.component
    },
    start,
    navigate,
    replace,
    back: (): void => view.history.back(),
    forward: (): void => view.history.forward(),
    onLeave(guard: LeaveGuard): () => void {
      activeGuard = guard
      return () => {
        if (activeGuard === guard) activeGuard = null
      }
    },
  }
}
