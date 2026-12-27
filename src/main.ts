import { createPinia } from 'pinia'
import { createApp } from 'vue'
import App from './App.vue'
import { isDesktop, setBackend } from './lib/api'
import './styles.css'

async function start() {
  // The saved theme arrives a moment later. Until then, follow the system, not white.
  if (matchMedia('(prefers-color-scheme: dark)').matches)
    document.documentElement.dataset.theme = 'dark'
  if (isDesktop()) setBackend((await import('./lib/desktop')).desktopBackend)
  else {
    // In a plain browser there is no Rust side, so only sample mail is possible.
    const { createSampleBackend } = await import('./lib/sample/backend')
    setBackend(createSampleBackend(Date.now(), { empty: location.hash === '#welcome' }))
  }
  createApp(App).use(createPinia()).mount('#app')
}

void start()
