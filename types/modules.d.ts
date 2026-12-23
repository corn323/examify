declare module '*?url' {
  const src: string
  export default src
}

declare module '*.svelte' {
  import type { Component } from 'svelte'
  const component: Component
  export default component
}

declare module '*.onnx' {
  const src: string
  export default src
}
