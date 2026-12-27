import { defineStore } from 'pinia'
import { ref } from 'vue'
import { toAppError } from '@/lib/api'

export type SettingsSection =
  'accounts' | 'ai' | 'sorting' | 'general' | 'privacy' | 'shortcuts' | 'about'

export interface Toast {
  id: number
  text: string
  tone: 'plain' | 'error'
  action?: { label: string; run: () => void | Promise<void> }
}

export const useUi = defineStore('ui', () => {
  const screen = ref<'mail' | 'settings'>('mail')
  const section = ref<SettingsSection>('accounts')
  const palette = ref(false)
  const shortcuts = ref(false)
  const pendingLink = ref<string | null>(null)
  const toasts = ref<Toast[]>([])
  const timers = new Map<number, ReturnType<typeof setTimeout>>()
  let nextToast = 1

  function dismiss(id: number) {
    clearTimeout(timers.get(id))
    timers.delete(id)
    toasts.value = toasts.value.filter((t) => t.id !== id)
  }

  function toast(
    text: string,
    options: Partial<Omit<Toast, 'id' | 'text'>> & { ms?: number } = {},
  ) {
    const { ms, ...rest } = options
    const item: Toast = { id: nextToast++, text, tone: 'plain', ...rest }
    // One undo at a time: a newer action replaces the older offer.
    for (const old of toasts.value) if (old.action && item.action) dismiss(old.id)
    toasts.value = [...toasts.value, item].slice(-3)
    timers.set(
      item.id,
      setTimeout(() => dismiss(item.id), ms ?? (item.tone === 'error' ? 9000 : 6000)),
    )
    return item.id
  }

  const reportError = (error: unknown) => toast(toAppError(error).message, { tone: 'error' })

  function openSettings(to: SettingsSection = 'accounts') {
    section.value = to
    screen.value = 'settings'
  }

  return {
    screen,
    section,
    palette,
    shortcuts,
    pendingLink,
    toasts,
    toast,
    dismiss,
    reportError,
    openSettings,
  }
})
