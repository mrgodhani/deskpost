import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Backend } from '@/lib/api'
import { createSampleBackend } from '@/lib/sample/backend'
import { FACTS, SAMPLE_THREADS } from '@/lib/sample/mail'
import type { AccountInput, View } from '@/lib/types'
import { start, text } from './helpers'

// facts.json is written by the app's own code (crates/ai/src/tests/sample.rs).
describe('the sample mailbox says what the app says', () => {
  it.each(FACTS.requests.map((r, i) => [i, r.task, r] as const))(
    'request %i, %s',
    async (_, task, expected) => {
      const api = createSampleBackend(expected.now)
      await api.saveSettings({ ...(await api.settings()), redactBeforeAi: expected.redact })
      await api.setAiKey('anthropic', 'made-up')
      const preview = await api.prepareAi({
        task,
        threadId: expected.thread + 1,
        instruction: expected.instruction,
        provider: 'anthropic',
      })
      expect(preview.payload).toBe(expected.payload)
      expect(preview.estimatedCostUsd).toBeCloseTo(expected.estimatedCostUsd!, 6)
      expect(preview).toMatchObject({
        messageCount: expected.messageCount,
        wordCount: expected.wordCount,
        redactedEmails: expected.redactedEmails,
        redactedPhones: expected.redactedPhones,
        estimatedInputTokens: expected.estimatedInputTokens,
      })
    },
  )

  it('names another model in the request, and does not guess its price', async () => {
    const api = createSampleBackend()
    await api.setAiKey('openai', 'made-up')
    const { settings } = (await api.aiProviders()).find((p) => p.settings.provider === 'openai')!
    await api.saveAiSettings({ ...settings, fastModel: 'another-model' })
    const preview = await api.prepareAi({
      task: 'summarize',
      threadId: 1,
      instruction: null,
      provider: 'openai',
    })
    expect(preview.payload).toContain('"model": "another-model"')
    expect(preview.estimatedCostUsd).toBeNull()
  })

  it('gives every sorted message its reason', async () => {
    const { items } = await createSampleBackend().threads({
      view: 'inbox',
      accountId: null,
      categoryId: null,
      search: null,
      unreadOnly: false,
      cursor: null,
      limit: 50,
    })
    const unsorted = items.filter((t) => !t.categoryId)
    expect(unsorted.map((t) => t.subject)).toEqual(['Could you quote for a second phase?'])
    for (const t of items) expect(!!t.reason?.text).toBe(!!t.categoryId)
    expect(FACTS.sorted).toHaveLength(SAMPLE_THREADS.length)
  })
})

const PACE = 60_000
const INPUT: AccountInput = {
  provider: 'fastmail',
  email: ' ada@quill.example ',
  displayName: ' Ada Quill ',
  username: '',
  password: 'made-up password',
  imap: { host: 'imap.fastmail.com', port: 993, tls: 'implicit' },
  smtp: { host: 'smtp.quill.example', port: 465, tls: 'implicit' },
}
const OTHER = { ...INPUT, email: 'studio@quill.example' }

const list = async (api: Backend, view: View = 'inbox') => {
  const all = { accountId: null, categoryId: null, search: null, unreadOnly: false, cursor: null }
  return (await api.threads({ ...all, view, limit: 200 })).items
}
const subjects = (view: View) =>
  SAMPLE_THREADS.filter((t) => (t.view ?? 'inbox') === view)
    .sort((a, b) => a.hoursAgo - b.hoursAgo)
    .map((t) => t.subject)
const turns = (n: number) => vi.advanceTimersByTimeAsync(n * PACE)
const states = async (api: Backend) =>
  (await api.syncStates()).map(({ phase, lastSuccess }) => [phase, lastSuccess !== null])

describe('the first run on sample mail', () => {
  // Time stands still unless a test moves it. Mounting the app needs a few milliseconds of it.
  beforeEach(() => void vi.useFakeTimers({ shouldAdvanceTime: true }))
  afterEach(() => void vi.useRealTimers())
  const firstRun = (pace = PACE) => createSampleBackend(Date.now(), { empty: true, pace })

  it('connects with any password, once the servers had time to answer', async () => {
    const api = firstRun()
    const done = vi.fn()
    const report = api.testAccount(INPUT)
    void report.then(done)
    await turns(0.5)
    expect(done).not.toHaveBeenCalled()
    await turns(0.5)
    expect(await report).toEqual({
      imap: { ok: true, message: 'Signed in to imap.fastmail.com to receive mail.' },
      smtp: { ok: true, message: 'Signed in to smtp.quill.example to send mail.' },
    })
    expect(await api.accounts()).toEqual([])
  })

  it('refuses one password in the words of the app, for each server', async () => {
    const api = firstRun(0)
    const input = { ...INPUT, password: 'refused' }
    const { imap, smtp } = await api.testAccount(input)
    expect(imap).toEqual({
      ok: false,
      message: expect.stringMatching(/^Fastmail did not accept this password\./),
    })
    expect(smtp).toEqual({
      ok: false,
      message: expect.stringMatching(/^smtp\.quill\.example did not accept this username and/),
    })
    await expect(api.addAccount(input)).rejects.toEqual({
      code: 'sign_in_failed',
      message: imap.message,
      retryable: false,
    })
    expect(await api.accounts()).toEqual([])
  })

  it('adds the account at once, as typed but for the password', async () => {
    const api = firstRun()
    const account = await api.addAccount(INPUT)
    expect(account).toEqual({
      id: expect.any(String),
      provider: 'fastmail',
      email: 'ada@quill.example',
      displayName: 'Ada Quill',
      username: 'ada@quill.example',
      auth: 'password',
      imap: INPUT.imap,
      smtp: INPUT.smtp,
      signature: '',
      aiAutoSort: false,
      aiAutoSortProvider: null,
      createdAt: expect.any(Number),
    })
    expect(await api.accounts()).toEqual([account])
    expect(await states(api)).toEqual([['syncing', false]])
    expect(await list(api)).toEqual([])
  })

  it('refuses an address that is already there', async () => {
    const api = firstRun(0)
    await api.addAccount(INPUT)
    await expect(api.addAccount({ ...INPUT, email: 'Ada@Quill.example' })).rejects.toMatchObject({
      code: 'account_exists',
      message: expect.stringContaining('already connected'),
    })
    expect(await api.accounts()).toHaveLength(1)
  })

  it('lets the mail arrive in batches, the newest of the inbox first', async () => {
    const api = firstRun()
    const { id } = await api.addAccount(INPUT)
    const inbox = subjects('inbox')
    for (const [batch, shown] of [10, inbox.length].entries()) {
      await turns(1)
      const items = await list(api)
      expect(items.map((t) => t.subject)).toEqual(inbox.slice(0, shown))
      expect((await api.counts(id)).inboxUnread).toBe(items.filter((t) => t.unread).length)
      expect(await states(api), `batch ${batch}`).toEqual([['syncing', false]])
      expect(await list(api, 'sent')).toEqual([])
    }
    for (const view of ['sent', 'archive', 'junk'] as const) {
      expect(await states(api)).toEqual([['syncing', false]])
      expect(await list(api, view)).toEqual([])
      await turns(1)
      expect((await list(api, view)).map((t) => t.subject)).toEqual(subjects(view))
    }
    expect(await states(api)).toEqual([['idle', true]])
    expect(vi.getTimerCount()).toBe(0)
  })

  it('tells about each batch once it can be read, then that all is up to date', async () => {
    const api = firstRun(0)
    const seen: unknown[] = []
    const total = async () => {
      const views = ['inbox', 'sent', 'archive', 'junk'] as const
      return (await Promise.all(views.map((view) => list(api, view)))).flat().length
    }
    await api.on('mail-changed', (payload) => void seen.push([payload, total()]))
    await api.on('sync-state', (state) => void seen.push([state, api.syncStates()]))
    const { id } = await api.addAccount(INPUT)
    await vi.advanceTimersByTimeAsync(0)
    const told = await Promise.all(seen.map((pair) => Promise.all(pair as unknown[])))
    const syncing = { accountId: id, phase: 'syncing', lastSuccess: null, message: null }
    const idle = { ...syncing, phase: 'idle', lastSuccess: expect.any(Number) }
    expect(told).toEqual([
      [syncing, [syncing]],
      ...[10, 16, 17, 18, 19].map((n) => [null, n]),
      [idle, [idle]],
    ])
  })

  it('gives all of it to the new account, sorted as in the full mailbox', async () => {
    const api = firstRun(0)
    const full = createSampleBackend()
    const { id } = await api.addAccount(INPUT)
    await vi.advanceTimersByTimeAsync(0)
    const me = { name: 'Ada Quill', email: 'ada@quill.example' }
    for (const view of ['inbox', 'archive', 'sent', 'junk'] as const) {
      const before = await list(full, view)
      const items = await list(api, view)
      const sorting = (all: typeof items) =>
        all.map((t) => [t.subject, t.categoryId, t.reason, t.unread, t.favourite])
      expect(sorting(items)).toEqual(sorting(before))
      for (const { accountId, id: thread } of items) {
        expect(accountId).toBe(id)
        for (const { from, to } of (await api.thread(thread)).messages)
          expect([from, ...to]).toContainEqual(me)
      }
    }
    expect(JSON.stringify(await list(api, 'sent'))).not.toContain('okafor')
  })

  it('stops when the account is removed while mail arrives', async () => {
    const api = firstRun()
    const { id } = await api.addAccount(INPUT)
    await turns(1)
    await api.removeAccount(id)
    expect(vi.getTimerCount()).toBe(0)
    const told = vi.fn()
    await api.on('mail-changed', told)
    await api.on('sync-state', told)
    await turns(9)
    expect(told).not.toHaveBeenCalled()
    expect(await list(api)).toEqual([])
    expect(await api.syncStates()).toEqual([])
    expect((await api.counts(null)).inboxUnread).toBe(0)

    await api.addAccount(INPUT)
    await turns(9)
    expect(await list(api)).toHaveLength(subjects('inbox').length)
  })

  it('does not say that mail is up to date while it arrives', async () => {
    const api = firstRun()
    await api.addAccount(INPUT)
    await turns(1)
    await api.syncNow(null)
    expect(await states(api)).toEqual([['syncing', false]])
  })

  it('adds a second account, which has no mail of its own', async () => {
    const api = firstRun()
    await api.addAccount(INPUT)
    const second = await api.addAccount(OTHER)
    expect(await states(api)).toEqual([
      ['syncing', false],
      ['syncing', false],
    ])
    await turns(9)
    expect(await states(api)).toEqual([
      ['idle', true],
      ['idle', true],
    ])
    expect((await list(api)).filter((t) => t.accountId === second.id)).toEqual([])
    expect(await list(api)).toHaveLength(subjects('inbox').length)
  })

  it('signs in with the browser once the provider is registered', async () => {
    const api = firstRun()
    const signIn = () => api.addOauthAccount('google', ' ada@quill.example ', 'Ada Quill')
    await expect(signIn()).rejects.toMatchObject({ code: 'oauth_not_set_up' })
    const registered = await api.setOauthClient('google', 'made-up id', 'made-up secret')
    expect(registered).toEqual({ google: true, microsoft: false })
    expect(await api.oauthStatus()).toEqual(registered)

    const waiting = signIn()
    await turns(3)
    expect(await api.accounts()).toEqual([])
    await turns(1)
    const account = await waiting
    expect(account).toMatchObject({
      provider: 'gmail',
      email: 'ada@quill.example',
      username: 'ada@quill.example',
      auth: 'oauth',
      imap: { host: 'imap.gmail.com' },
      smtp: { host: 'smtp.gmail.com' },
    })
    await turns(9)
    expect(await list(api)).toHaveLength(subjects('inbox').length)
    expect(await states(api)).toEqual([['idle', true]])

    const again = expect(signIn()).rejects.toMatchObject({ code: 'account_exists' })
    await turns(4)
    await again
    expect(await api.setOauthClient('google', null, null)).toEqual({
      google: false,
      microsoft: false,
    })
  })

  describe('giving up browser sign-in', () => {
    const cancelled = {
      code: 'oauth_cancelled',
      message: 'Sign-in was cancelled. Nothing was changed.',
      retryable: false,
    }
    const microsoft = async (pace?: number) => {
      const api = firstRun(pace)
      await api.setOauthClient('microsoft', 'made-up id', null)
      return { api, signIn: () => api.addOauthAccount('microsoft', 'ada@outlook.com', 'Ada') }
    }
    it.each([PACE, 0])('ends the wait at once, at pace %i', async (pace) => {
      const { api, signIn } = await microsoft(pace)
      const refused = expect(signIn()).rejects.toEqual(cancelled)
      await api.cancelOauth()
      await refused
      expect(vi.getTimerCount()).toBe(0)
      expect(await api.accounts()).toEqual([])
    })
    it('happens to a first attempt when a second one starts', async () => {
      const { api, signIn } = await microsoft()
      const first = expect(signIn()).rejects.toEqual(cancelled)
      const second = signIn()
      await first
      await turns(4)
      expect(await api.accounts()).toEqual([await second])
    })
  })

  it('fills the inbox of the app while a person looks on', async () => {
    const api = firstRun()
    await api.addAccount(INPUT)
    await start(api)
    const [newest, oldest] = [subjects('inbox')[0]!, subjects('inbox').at(-1)!]
    expect(text()).not.toContain(newest)
    await turns(1)
    await vi.waitFor(() => expect(text()).toContain(newest))
    expect(text()).not.toContain(oldest)
    await turns(4)
    await vi.waitFor(() => expect(text()).toContain(oldest))
  })

  it('is for a new person only: the full mailbox connects to nothing', async () => {
    const api = createSampleBackend()
    for (const call of [
      api.testAccount(INPUT),
      api.addAccount(INPUT),
      api.addOauthAccount('google', 'ada@quill.example', 'Ada'),
      api.setOauthClient('google', 'made-up id', null),
    ])
      await expect(call).rejects.toMatchObject({ code: 'sample' })
    expect(await api.accounts()).toHaveLength(2)
    expect(await api.oauthStatus()).toEqual({ google: false, microsoft: false })
  })
})
