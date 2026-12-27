import { createPinia } from 'pinia'
import { createApp } from 'vue'
import App from './App.vue'
import { isDesktop, setBackend } from './lib/api'
import './styles.css'

async function start() {
  // The saved theme arrives a moment later. Until then, follow the system, not white.
  if (matchMedia('(prefers-color-scheme: dark)').matches)
    document.documentElement.dataset.theme = 'dark'
  if (import.meta.env.DEV && !isDesktop()) {
    // The dev server in a browser has no Rust side, so it runs on invented mail.
    const { createSampleBackend } = await import('./lib/sample/backend')
    setBackend(createSampleBackend(Date.now(), { empty: location.hash === '#welcome' }))
  } else setBackend((await import('./lib/desktop')).desktopBackend)
  createApp(App).use(createPinia()).mount('#app')
}

void start()
