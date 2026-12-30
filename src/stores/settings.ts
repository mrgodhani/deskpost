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

  async function load() {
    if (!media && typeof matchMedia === 'function') {
      media = matchMedia('(prefers-color-scheme: dark)')
      media.addEventListener('change', paint)
    }
    try {
      values.value = { ...DEFAULTS, ...(await useBackend().settings()) }
    } finally {
      paint()
    }
  }

  async function update(patch: Partial<Settings>) {
    const before = values.value
    values.value = { ...before, ...patch }
    paint()
    try {
      await useBackend().saveSettings(values.value)
    } catch (error) {
      values.value = before
      paint()
      useUi().reportError(error)
    }
  }

  return { values, load, update }
})
