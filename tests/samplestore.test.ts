import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Backend, BackendEvents } from '@/lib/api'
import { createSampleBackend } from '@/lib/sample/backend'
import { SAMPLE_CATEGORIES, SAMPLE_RULES } from '@/lib/sample/mail'
import recorded from '@/lib/sample/played.json'
import script from '@/lib/sample/steps.json'
import type { ThreadList, View } from '@/lib/types'

const HOUR = 3_600_000
const VIEWS: View[] = ['inbox', 'favourites', 'snoozed', 'sent', 'archive', 'trash', 'junk']

/** As `Names` in crates/core/tests/sample.rs: `draft-1` stands for the first new draft. */
function createNames() {
  const given = new Map<string, unknown>()
  const count: Record<string, number> = {}
  for (const { id } of SAMPLE_RULES) given.set(`rule ${id}`, id)
  for (const { id } of SAMPLE_CATEGORIES) given.set(`category "${id}"`, id)

  const name = (kind: string, id: unknown) => {
    if (id === null || id === 0) return id
    const key = `${kind} ${JSON.stringify(id)}`
    if (!given.has(key)) given.set(key, `${kind}-${(count[kind] = (count[kind] ?? 0) + 1)}`)
    return given.get(key)
  }
  const KINDS: Record<string, string> = {
    categoryId: 'category',
    ruleId: 'rule',
    undoToken: 'undo',
    nextCursor: 'cursor',
  }
  const put = (answer: unknown, ids?: string): unknown => {
    if (Array.isArray(answer)) return answer.map((one) => put(one, ids))
    if (answer === null || typeof answer !== 'object') return answer
    return Object.fromEntries(
      Object.entries(answer).map(([key, value]) => {
        if (key === 'id' && ids) return [key, name(ids, value)]
        if (KINDS[key]) return [key, name(KINDS[key], value)]
        if (key === 'draft') return [key, put(value, 'draft')]
        if (key === 'categories')
          return [
            key,
            Object.fromEntries(
              Object.entries(value as object).map(([id, n]) => [name('category', id), n]),
            ),
          ]
        return [key, put(value)]
      }),
    )
  }
  /** What a step gives a call, with ids for names and a time for `now+3h`. */
  const meant = (value: unknown): unknown => {
    if (Array.isArray(value)) return value.map(meant)
    if (value !== null && typeof value === 'object')
      return Object.fromEntries(Object.entries(value).map(([key, one]) => [key, meant(one)]))
    if (typeof value !== 'string') return value
    const hours = /^now\+(\d+)h$/.exec(value)
    if (hours) return Date.now() + Number(hours[1]) * HOUR
    const key = [...given].find(([, named]) => named === value)?.[0]
    return key ? JSON.parse(key.slice(key.indexOf(' ') + 1)) : value
  }
  return { put, meant }
}

/** What the `id` in the answer to a call is one of. */
const IDS: Record<string, string> = {
  categories: 'category',
  saveCategory: 'category',
  rules: 'rule',
  saveRule: 'rule',
  drafts: 'draft',
  saveDraft: 'draft',
  openDraft: 'draft',
  cancelSend: 'draft',
  outbox: 'outbox',
  send: 'outbox',
}

/** Plays a part of the script on the sample mailbox. Returns the answers and the events. */
async function play(steps: unknown[][]) {
  const api = createSampleBackend(script.now)
  // The sample begins with drafts of its own, and the store with none.
  for (const { id } of await api.drafts()) await api.deleteDraft(id)
  const names = createNames()
  const heard: [string, string][] = []
  let call = ''
  for (const event of ['mail-changed', 'outbox-changed', 'drafts-changed'] as const)
    await api.on<keyof BackendEvents>(event, () => void heard.push([call, event]))

  const list = (given: unknown) => ({ ...script.list, ...(given as object) }) as ThreadList
  const page = (given: unknown) => api.threads({ ...script.list, ...list(given) })
  const sorted = (ids: number[]) => ids.toSorted((a, b) => a - b)
  const own: Record<string, (...given: never[]) => Promise<unknown>> = {
    threads: async (given: object) => {
      const { items, nextCursor } = await page(given)
      return { ids: items.map((t) => t.id), nextCursor }
    },
    rows: async (given: object) => (await page(given)).items,
    summary: async (id: number) => (await api.thread(id)).summary,
    listed: async (given: object, ids: number[]) => sorted(await api.listed(list(given), ids)),
    places: async (ids: number[]) => {
      const places: Partial<Record<View, number[]>> = {}
      for (const view of VIEWS) {
        const there = sorted(await api.listed(list({ view }), ids))
        if (there.length) places[view] = there
      }
      return places
    },
    saveDraft: (given: object) => api.saveDraft({ ...script.draft, ...given } as never),
    send: (given: object, at: number | null) =>
      api.send({ ...script.draft, ...given } as never, at),
    wait: (hours: number) => vi.advanceTimersByTimeAsync(hours * HOUR),
  }

  const answers = []
  for (const step of steps) {
    call = step[0] as string
    const does = (own[call] ?? api[call as keyof Backend]) as (...given: unknown[]) => unknown
    try {
      const answer = await does(...step.slice(1).map(names.meant))
      const gives = call === 'wait' ? null : (answer ?? null)
      answers.push({ step, gives: names.put(gives, IDS[call]) })
    } catch (error) {
      if (error instanceof Error) throw error
      answers.push({ step, fails: error })
    }
  }
  return { answers, heard }
}

// played.json is written by the real store (crates/core/tests/sample.rs).
describe('the sample mailbox answers as the store does', () => {
  beforeEach(() => void vi.useFakeTimers({ now: script.now }))
  afterEach(() => void vi.useRealTimers())

  it.each(script.parts.map((part, i) => [part.what, part.steps, recorded[i]] as const))(
    '%s',
    async (what, steps, expected) => {
      const { answers } = await play(steps)
      expect(expected?.what).toBe(what)
      expect(expected?.steps).toHaveLength(steps.length)
      // One by one, so that the first difference is the one that is shown.
      answers.forEach((answer, i) => expect(answer).toEqual(expected?.steps[i]))
    },
  )

  // The store sends no events, so they are not in the record: the commands do
  // (src-tauri/src/commands.rs), and only for the outbox.
  it('sends the events of the commands and no other', async () => {
    const heard = []
    for (const part of script.parts) heard.push(...(await play(part.steps)).heard)
    const sends = ['send', 'cancelSend', 'wait']
    expect(new Set(heard.map(([, event]) => event))).toEqual(new Set(['outbox-changed']))
    expect(new Set(heard.map(([call]) => call))).toEqual(new Set(sends))
  })
})
