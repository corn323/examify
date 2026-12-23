import { mount } from 'svelte'
import 'katex/dist/katex.min.css'
import '@/assets/css/main.css'
import App from '@/App.svelte'

const target = document.getElementById('app')
if (!target) throw new Error('missing #app element')

mount(App, { target })
