import type { Component } from 'svelte'
import HomePage from '@/pages/index.svelte'
import NotFoundPage from '@/pages/not-found.svelte'
import { createHashRouter, type RouteDefinition, type RouteLocation } from '@/lib/hash-router'

const routes: RouteDefinition<Component>[] = [
  { pattern: '/', segments: [], load: async () => ({ default: HomePage }) },
  { pattern: '/introduction', segments: ['introduction'], load: () => import('@/pages/introduction.svelte') },
  { pattern: '/ocr', segments: ['ocr'], load: () => import('@/pages/ocr.svelte') },
  { pattern: '/settings', segments: ['settings'], load: () => import('@/pages/settings.svelte') },
  { pattern: '/templates', segments: ['templates'], load: () => import('@/pages/templates.svelte') },
  { pattern: '/exams', segments: ['exams'], load: () => import('@/pages/exams/index.svelte') },
  { pattern: '/exams/new', segments: ['exams', 'new'], load: () => import('@/pages/exams/new.svelte') },
  { pattern: '/exams/:id', segments: ['exams', ':id'], load: () => import('@/pages/exams/[id].svelte') },
  { pattern: '/questions', segments: ['questions'], load: () => import('@/pages/questions/index.svelte') },
  { pattern: '/questions/new', segments: ['questions', 'new'], load: () => import('@/pages/questions/new.svelte') },
  { pattern: '/questions/:id', segments: ['questions', ':id'], load: () => import('@/pages/questions/[id].svelte') },
]

let location = $state<RouteLocation<Component>>({
  path: '/',
  params: {},
  query: new URLSearchParams(),
  component: null,
})

const hashRouter = createHashRouter<Component>({
  routes,
  loadNotFound: async () => ({ default: NotFoundPage }),
  view: window,
  onChange: (next) => {
    location = next
  },
})

export const router = {
  get path(): string {
    return location.path
  },
  get params(): Record<string, string> {
    return location.params
  },
  get query(): URLSearchParams {
    return location.query
  },
  get component(): Component | null {
    return location.component
  },
  start: hashRouter.start,
  navigate: hashRouter.navigate,
  replace: hashRouter.replace,
  back: hashRouter.back,
  forward: hashRouter.forward,
  onLeave: hashRouter.onLeave,
}
