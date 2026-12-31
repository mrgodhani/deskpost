import { defineStore } from 'pinia'
import { ref } from 'vue'
import { useBackend } from '@/lib/api'
import type { Settings } from '@/lib/types'
import { useUi } from './ui'

const DEFAULTS: Settings = {
  theme: 'system',
  density: 'comfortable',
  undoSendSeconds: 10,
  loadRemoteImages: false,
  confirmLinks: true,
  notifications: true,
  redactBeforeAi: true,
  defaultAiProvider: null,
  syncDays: 90,
  sidebarWidth: null,
  listWidth: null,
  readingPane: 'right',
  sidebarHidden: false,
  listHeight: null,
  singleKeyShortcuts: true,
  automaticUpdateChecks: null,
}

export const useSettings = defineStore('settings', () => {
  const values = ref<Settings>({ ...DEFAULTS })
  let media: MediaQueryList | null = null

  function paint() {
    const { theme, density } = values.value
    const dark = theme === 'dark' || (theme === 'system' && !!media?.matches)
    document.documentElement.dataset.theme = dark ? 'dark' : 'light'
    document.documentElement.dataset.density = density
  }

  /** What the last save or load left. The choices still waiting to be saved are shown over it. */
  let saved = values.value
  const waiting: Partial<Settings>[] = []
  let queue = Promise.resolve()

  async function load() {
    if (!media && typeof matchMedia === 'function') {
      media = matchMedia('(prefers-color-scheme: dark)')
      media.addEventListener('change', paint)
    }
    try {
      saved = { ...DEFAULTS, ...(await useBackend().settings()) }
      values.value = Object.assign({}, saved, ...waiting)
    } finally {
      paint()
    }
  }

  async function save(patch: Partial<Settings>) {
    const next = { ...saved, ...patch }
    try {
      await useBackend().saveSettings(next)
      saved = next
      waiting.shift()
    } catch (error) {
      // Only this choice goes back, and not one made since.
      waiting.shift()
      values.value = Object.assign({}, saved, ...waiting)
      paint()
      useUi().reportError(error)
    }
  }

  /** Shows at once. Saved one after another, so that each save has only what was kept before it. */
  function update(patch: Partial<Settings>) {
    waiting.push(patch)
    values.value = { ...values.value, ...patch }
    paint()
    return (queue = queue.then(() => save(patch)))
  }

  return { values, load, update }
})
