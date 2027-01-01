import { defineStore } from 'pinia'
import { ref, shallowRef } from 'vue'
import { toAppError } from '@/lib/api'

export type SettingsSection =
  'accounts' | 'ai' | 'agents' | 'sorting' | 'general' | 'privacy' | 'shortcuts' | 'about'

export interface Toast {
  id: number
  text: string
  tone: 'plain' | 'error'
  /** `undoes` is set where it takes back what the toast says. */
  action?: { label: string; run: () => void | Promise<void>; undoes?: boolean }
}

export type ToastOptions = Partial<Omit<Toast, 'id' | 'text'>> & {
  /** `Infinity` keeps it until the user closes it. */
  ms?: number
  /** The offer ends on time, so holding the pointer on it must not keep it up. */
  deadline?: boolean
}

export const useUi = defineStore('ui', () => {
  const screen = ref<'mail' | 'settings'>('mail')
  const section = ref<SettingsSection>('accounts')
  /** The heading in that section to land on, by its id, until the section has done so. */
  const anchor = ref<string | null>(null)
  /** The mailbox list, when the window has no room to keep it beside the mail. */
  const drawer = ref(false)
  const palette = ref(false)
  const shortcuts = ref(false)
  const pendingLink = ref<string | null>(null)
  /** Nothing takes input, not even an open dialog, as Deskpost is about to restart. */
  const blocked = ref(false)
  const toasts = ref<Toast[]>([])
  interface Timer {
    handle: ReturnType<typeof setTimeout>
    until: number
    left: number
    deadline: boolean
  }
  const timers = new Map<number, Timer>()
  let nextToast = 1
  /** What Z and the Undo command take back: the newest thing that can be. */
  const lastUndo = shallowRef<(() => unknown) | null>(null)

  function offerUndo(run: () => unknown, ms?: number) {
    lastUndo.value = run
    if (ms !== undefined) setTimeout(() => lastUndo.value === run && (lastUndo.value = null), ms)
  }

  function undo() {
    const run = lastUndo.value
    lastUndo.value = null
    // The toast that offered it would otherwise offer it a second time.
    for (const t of toasts.value) if (t.action?.run === run) dismiss(t.id)
    return run?.()
  }

  function dismiss(id: number) {
    clearTimeout(timers.get(id)?.handle)
    timers.delete(id)
    toasts.value = toasts.value.filter((t) => t.id !== id)
  }

  const arm = (id: number, ms: number, deadline: boolean) =>
    timers.set(id, {
      handle: setTimeout(() => dismiss(id), ms),
      until: Date.now() + ms,
      left: ms,
      deadline,
    })

  /** A toast stays while the pointer or the focus is on it. */
  function hold(id: number) {
    const timer = timers.get(id)
    if (!timer || timer.deadline) return
    clearTimeout(timer.handle)
    timer.left = Math.max(0, timer.until - Date.now())
    timer.until = Infinity
  }

  function release(id: number) {
    const timer = timers.get(id)
    if (timer?.until === Infinity) arm(id, Math.max(timer.left, 2000), false)
  }

  function runAction(item: Toast) {
    dismiss(item.id)
    if (lastUndo.value === item.action?.run) lastUndo.value = null
    void item.action?.run()
  }

  function toast(text: string, options: ToastOptions = {}) {
    const { ms, deadline = false, ...rest } = options
    const item: Toast = { id: nextToast++, text, tone: 'plain', ...rest }
    // One undo at a time: a newer one replaces the older offer. Other buttons stay.
    if (item.action?.undoes) for (const old of toasts.value) if (old.action?.undoes) dismiss(old.id)
    // Three at a time. One that stays until it is closed never makes room for another.
    const oldest = toasts.value.find((t) => timers.has(t.id))
    if (toasts.value.length > 2 && oldest) dismiss(oldest.id)
    toasts.value = [...toasts.value, item]
    const stay = ms ?? (item.tone === 'error' ? 9000 : 6000)
    if (stay !== Infinity) arm(item.id, stay, deadline)
    return item.id
  }

  const reportError = (error: unknown) => toast(toAppError(error).message, { tone: 'error' })

  /** With `at`, the section scrolls to that heading and gives it the focus. */
  function openSettings(to: SettingsSection = 'accounts', at: string | null = null) {
    section.value = to
    anchor.value = at
    screen.value = 'settings'
  }

  return {
    screen,
    section,
    anchor,
    drawer,
    palette,
    shortcuts,
    pendingLink,
    blocked,
    toasts,
    toast,
    dismiss,
    hold,
    release,
    runAction,
    lastUndo,
    offerUndo,
    undo,
    reportError,
    openSettings,
  }
})
