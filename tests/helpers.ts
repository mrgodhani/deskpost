import { flushPromises, mount, type DOMWrapper, type VueWrapper } from '@vue/test-utils'
import { createPinia, disposePinia, setActivePinia } from 'pinia'
import { DOMWrapper as Wrapper } from '@vue/test-utils'
import { onTestFinished, vi } from 'vitest'
import App from '@/App.vue'
// Loaded here already, as the app loads them only when they are needed.
import '@/components/CannotOpen.vue'
import '@/components/Welcome.vue'
import '@/components/settings/About.vue'
import '@/components/settings/AddAccount.vue'
import '@/components/settings/Agents.vue'
import '@/components/settings/AiProviders.vue'
import '@/components/ui/Calendar.vue'
import { setBackend, type Backend, type BackendEvents } from '@/lib/api'
import { createSampleBackend, type SampleOptions } from '@/lib/sample/backend'
import type { ThreadAction } from '@/lib/types'

/** What the app does when it hears that a sync stored something. */
let synced = () => {}

/** Mounts the whole app on the sample mailbox. Single calls can be replaced. */
export async function start(replace: Partial<Backend> = {}, options: SampleOptions = {}) {
  const api = { ...createSampleBackend(Date.now(), options), ...replace } as Backend
  const { on } = api
  api.on = async <K extends keyof BackendEvents>(
    event: K,
    handler: (payload: BackendEvents[K]) => void,
  ) => {
    if (event === 'mail-changed') synced = () => handler(null as BackendEvents[K])
    return on(event, handler)
  }
  setBackend(api)
  const pinia = createPinia()
  // A timer left over could make it the active one again in the middle of a later test.
  onTestFinished(() => disposePinia(pinia))
  setActivePinia(pinia)
  const app = mount(App, { global: { plugins: [pinia] }, attachTo: document.body })
  await settle()
  return { app, api }
}

/**
 * Changes mail as another device does. A sync brings that in and says so, unlike a command, which
 * only answers.
 */
export async function elsewhere(api: Backend, ids: number[], action: ThreadAction) {
  await api.apply(ids, action)
  synced()
}

export async function settle() {
  await flushPromises()
  await new Promise((done) => setTimeout(done, 0))
  await flushPromises()
}

/** Holds the calls back until the test lets them go, and then really makes them. */
export function held<A extends unknown[], R>(real: (...args: A) => Promise<R>) {
  const waiting: (() => void)[] = []
  const call = vi.fn(async (...args: A) => {
    await new Promise<void>((go) => waiting.push(go))
    return real(...args)
  })
  const go = async () => {
    waiting.splice(0).forEach((next) => next())
    await settle()
  }
  return { call, go }
}

export const dialog = () => document.querySelector('dialog')

/** Every way to leave a dialog but its own buttons: Close, a click beside it, and Escape. */
export async function leave(at: HTMLDialogElement) {
  await click('Close', at)
  at.click()
  at.dispatchEvent(new Event('cancel', { cancelable: true }))
  await settle()
}

export const body = () => new Wrapper(document.body)
export const text = () => document.body.textContent!.replace(/\s+/g, ' ')

/** Finds a control the way a person would: by its visible or accessible name. */
export function control(
  name: string | RegExp,
  scope: Element = document.body,
): DOMWrapper<Element> {
  const same = (value: string | null | undefined) => {
    const clean = value?.replace(/\s+/g, ' ').trim() ?? ''
    return typeof name === 'string' ? clean === name : name.test(clean)
  }
  const found = [...scope.querySelectorAll('button, input, select, textarea, [role=option]')].find(
    (el) =>
      same(el.getAttribute('aria-label')) ||
      same(el.textContent) ||
      [...((el as HTMLInputElement).labels ?? [])].some((l) => same(l.textContent)),
  )
  if (!found) throw new Error(`No control named ${name}`)
  return new Wrapper(found)
}

export async function click(name: string | RegExp, scope?: Element) {
  await control(name, scope).trigger('click')
  await settle()
}

export async function fill(name: string | RegExp, value: string) {
  await control(name).setValue(value)
  await settle()
}

/** Chooses a day and a time in the menu of Snooze or Send later. Its button is still to press. */
export async function setTime(ms: number, scope: Element = document.body) {
  const time = new Date(ms)
  const day = time.toLocaleDateString([], {
    weekday: 'long',
    day: 'numeric',
    month: 'long',
    year: 'numeric',
  })
  if (!scope.querySelector(`[aria-label="${day}"]`)) await click('Next month', scope)
  await click(day, scope)
  // Two digits for the hour, as 3 alone is the afternoon in some regions.
  await control('Time', scope).setValue(time.toTimeString().slice(0, 5))
  await settle()
}

export async function press(key: string, init: KeyboardEventInit = {}) {
  document.dispatchEvent(
    new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...init }),
  )
  await settle()
}

export const region = (label: string) => {
  const el = document.querySelector(`[aria-label="${label}"]`)
  if (!el) throw new Error(`No region named ${label}`)
  return el
}

export type { VueWrapper }

/**
 * What Rust says in the background, said by the test. As in the app, everything that listens to
 * an event hears it, until it stops listening.
 */
export function announcer(sample: Backend) {
  const listening = new Map<string, Set<(payload: never) => void>>()
  const on: Backend['on'] = async (event, handler) => {
    const handlers = listening.get(event) ?? new Set()
    listening.set(event, handlers.add(handler as never))
    const stop = await sample.on(event, handler)
    return () => {
      handlers.delete(handler as never)
      stop()
    }
  }
  const tell = async <K extends keyof BackendEvents>(event: K, payload: BackendEvents[K]) => {
    listening.get(event)?.forEach((handler) => handler(payload as never))
    await settle()
  }
  return { on, tell }
}
