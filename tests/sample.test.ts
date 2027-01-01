import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Backend } from '@/lib/api'
import { AGENT } from '@/lib/sample/agent'
import { createSampleBackend } from '@/lib/sample/backend'
import { FACTS, SAMPLE_THREADS } from '@/lib/sample/mail'
import microsoft from '@/lib/sample/microsoft.json'
import type { AccountInput, AiProvider, View } from '@/lib/types'
import { start, text } from './helpers'

/** A made-up key with its conditions confirmed. */
const ready = async (api: Backend, provider: AiProvider) => {
  await api.setAiKey(provider, 'made-up')
  const { settings } = (await api.aiProviders()).find((p) => p.settings.provider === provider)!
  await api.saveAiSettings({ ...settings, conditionsConfirmed: true })
}

// facts.json is written by the app's own code (crates/ai/src/tests/sample.rs).
describe('the sample mailbox says what the app says', () => {
  it.each(FACTS.requests.map((r, i) => [i, r.task, r] as const))(
    'request %i, %s',
    async (_, task, expected) => {
      const api = createSampleBackend(expected.now)
      await api.saveSettings({ ...(await api.settings()), redactBeforeAi: expected.redact })
      await ready(api, 'anthropic')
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
        hidden: expected.hidden,
        estimatedInputTokens: expected.estimatedInputTokens,
      })
    },
  )

  it.each(FACTS.drafts.map((d, i) => [i, d] as const))(
    'new message %i',
    async (_, { now, redact, signed, instruction, to, subject, ...expected }) => {
      const api = createSampleBackend(now)
      await api.saveSettings({ ...(await api.settings()), redactBeforeAi: redact })
      await api.updateAccount('work', { signature: signed ? 'Sam Okafor\nOkafor Design' : ' \n' })
      await ready(api, 'anthropic')
      const ask = { accountId: 'work', to, subject, instruction, provider: 'anthropic' } as const
      const preview = await api.prepareAiMessage(ask)
      const { estimatedCostUsd, ...exact } = expected
      expect(preview).toMatchObject({ ...exact, task: 'draftMessage' })
      expect(preview.estimatedCostUsd).toBeCloseTo(estimatedCostUsd!, 6)
      await expect(api.prepareAiMessage({ ...ask, instruction: ' ' })).rejects.toMatchObject({
        code: 'ai_no_instruction',
      })
    },
  )

  it('names another model in the request, and does not guess its price', async () => {
    const api = createSampleBackend()
    await ready(api, 'openai')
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

  it('uses the first provider that may be used, not the first key', async () => {
    const api = createSampleBackend()
    const ask = { task: 'summarize', threadId: 1, instruction: null, provider: null } as const
    await expect(api.prepareAi(ask)).rejects.toMatchObject({ code: 'ai_not_ready' })
    await api.setAiKey('openai', 'made-up')
    await expect(api.prepareAi(ask)).rejects.toMatchObject({
      code: 'ai_not_ready',
      message: "Confirm OpenAI's conditions for this key.",
    })
    await ready(api, 'openrouter')
    expect((await api.prepareAi(ask)).provider).toBe('openrouter')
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

  it.each(microsoft.domains)('has no servers for an address at %s', async (domain) => {
    for (const api of [firstRun(0), createSampleBackend()])
      for (const provider of [null, 'custom'] as const)
        await expect(api.accountPresetFor(` Ada@${domain.toUpperCase()} `, provider)).rejects.toBe(
          microsoft.address,
        )
  })

  it.each([
    ['address', { email: ' Ada@Outlook.com ' }],
    ...microsoft.servers.flatMap((host) => [
      ['server', { imap: { ...INPUT.imap, host } }] as const,
      ['server', { smtp: { ...INPUT.smtp, host: ` ${host.toUpperCase()} ` } }] as const,
    ]),
  ] as const)('refuses a Microsoft %s before all else: %o', async (what, change) => {
    const api = firstRun()
    // Neither the password nor the time a server takes comes into it.
    const input = { ...INPUT, password: 'refused', ...change }
    await expect(api.testAccount(input)).rejects.toBe(microsoft[what])
    await expect(api.addAccount(input)).rejects.toBe(microsoft[what])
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
    for (const call of [api.testAccount(INPUT), api.addAccount(INPUT)])
      await expect(call).rejects.toMatchObject({ code: 'sample' })
    expect(await api.accounts()).toHaveLength(2)
  })
})

describe('agents in the sample mailbox', () => {
  it('has agent access off, with the helper where the Mac app has it', async () => {
    const api = createSampleBackend()
    expect(await api.agentsState()).toEqual({
      offered: true,
      allowed: false,
      helper: '/Applications/Sortwren.app/Contents/MacOS/sortwren-mcp',
      refused: 0,
      listening: false,
      notListening: null,
      news: { agents: 0, name: null, read: 0, changed: 0 },
      waitForReview: false,
    })
    await api.allowAgents(true)
    expect(await api.agentsState()).toMatchObject({ allowed: true, listening: true })
    await api.allowAgents(false)
    expect((await api.agentsState()).allowed).toBe(false)
  })

  it('gives a new agent a key once and no access to any account', async () => {
    const api = createSampleBackend()
    const { agent, key } = await api.addAgent('  Claude Code ')
    expect(key).toMatch(/^sortwren_agent_[0-9a-f]{64}$/)
    expect(await api.agents()).toEqual([
      {
        ...agent,
        name: 'Claude Code',
        access: [],
        inUse: false,
        changesStopped: null,
        workStopped: false,
      },
    ])
    expect(JSON.stringify(await api.agents())).not.toContain(key)
    const next = await api.renewAgentKey(agent.id)
    expect(next).toMatch(/^sortwren_agent_[0-9a-f]{64}$/)
    expect(next).not.toBe(key)
    expect((await api.addAgent('Codex')).key).not.toBe(next)
  })

  it('wants a name of its own for each agent', async () => {
    const api = createSampleBackend()
    await api.addAgent('Claude Code')
    for (const name of ['', '   ', 'claude  CODE', 'x'.repeat(41)])
      await expect(api.addAgent(name)).rejects.toMatchObject({ code: 'agent_name' })
    expect(await api.agents()).toHaveLength(1)
  })

  it('refuses the names the app refuses: more than one line, or a character that does not show', async () => {
    const api = createSampleBackend()
    await api.addAgent('Claude Code')
    const tooLong = { code: 'agent_name', message: AGENT.errors.nameTooLong.message }
    const hidden = ['\u2028', '\u2029', '\u200b', '\u200d', '\u200f', '\u202a', '\u202e']
    for (const c of [...hidden, '\u2066', '\u2069', '\ufeff', '\n', '\t', '\u0085', '\u007f'])
      await expect(api.addAgent(`Harbour${c}master`)).rejects.toMatchObject(tooLong)
    // At an end too, where the app takes away only what is a space.
    await expect(api.addAgent('\ufeffCodex')).rejects.toMatchObject(tooLong)
    await expect(api.addAgent('Codex\u200b')).rejects.toMatchObject(tooLong)
    // It cannot stand beside the name it looks like.
    await expect(api.addAgent('Claude\u200b Code')).rejects.toMatchObject(tooLong)
    const taken = { code: 'agent_name', message: AGENT.errors.nameTaken.message }
    for (const same of ['Claude\u00a0code', 'claude \u2003 CODE'])
      await expect(api.addAgent(same)).rejects.toMatchObject(taken)
    expect(await api.agents()).toHaveLength(1)
    // Spaces and line ends around a name are no part of it.
    expect((await api.addAgent(' \u00a0Codex \n')).agent.name).toBe('Codex')
    expect((await api.addAgent('é'.repeat(40))).agent.name).toHaveLength(40)
  })

  it('asks for consent before the first level in an account, and never again', async () => {
    const api = createSampleBackend()
    const { agent } = await api.addAgent('Claude Code')
    const access = async () => (await api.agents())[0]!.access
    await expect(api.setAgentLevel(agent.id, 'work', 'read', false)).rejects.toMatchObject({
      code: 'agent_consent',
    })
    await api.setAgentLevel(agent.id, 'work', 'none', false)
    expect(await access()).toEqual([])
    await api.setAgentLevel(agent.id, 'work', 'read', true)
    await api.setAgentLevel(agent.id, 'work', 'draft', false)
    expect(await access()).toEqual([{ accountId: 'work', level: 'draft' }])
    await api.setAgentLevel(agent.id, 'work', 'none', false)
    await api.setAgentLevel(agent.id, 'work', 'organise', false)
    expect(await access()).toEqual([{ accountId: 'work', level: 'organise' }])
    await expect(api.setAgentLevel(agent.id, 'nowhere', 'read', true)).rejects.toMatchObject({
      code: 'not_found',
    })
    await api.removeAccount('work')
    expect(await access()).toEqual([])
  })

  it('erases the drafts and the outgoing mail of an account with it', async () => {
    vi.useFakeTimers()
    try {
      const api = createSampleBackend()
      const [open] = await api.drafts()
      const other = await api.saveDraft({ ...open!, id: 0, accountId: 'home' })
      const later = await api.send({ ...other, id: 0 }, Date.now() + 60_000)
      await api.send({ ...open!, id: 0 }, Date.now() + 60_000)
      const told: string[] = []
      await api.on('mail-changed', () => told.push('mail'))
      await api.on('outbox-changed', () => told.push('outbox'))
      await api.removeAccount('work')
      expect((await api.drafts()).map((d) => d.id)).toEqual([other.id])
      expect((await api.outbox()).map((o) => o.id)).toEqual([later.id])
      expect((await api.counts(null)).drafts).toBe(1)
      expect(vi.getTimerCount()).toBe(1)
      expect(told).toEqual(['mail', 'outbox'])
    } finally {
      vi.useRealTimers()
    }
  })

  it('pauses and removes an agent, and knows none that is gone', async () => {
    const api = createSampleBackend()
    const { agent } = await api.addAgent('Claude Code')
    await api.pauseAgent(agent.id, true)
    expect((await api.agents())[0]!.paused).toBe(true)
    await api.pauseAgent(agent.id, false)
    expect((await api.agents())[0]!.paused).toBe(false)
    await api.removeAgent(agent.id)
    expect(await api.agents()).toEqual([])
    const gone = { code: 'not_found' }
    await expect(api.removeAgent(agent.id)).rejects.toMatchObject(gone)
    await expect(api.pauseAgent(agent.id, true)).rejects.toMatchObject(gone)
    await expect(api.renewAgentKey(agent.id)).rejects.toMatchObject(gone)
    await expect(api.setAgentLevel(agent.id, 'work', 'read', true)).rejects.toMatchObject(gone)
  })

  it('lists nothing that agents did, since none connects', async () => {
    const api = createSampleBackend()
    expect(await api.agentLog(null)).toEqual([])
    expect(await api.agentLog(7)).toEqual([])
    await api.clearAgentLog()
    await expect(api.undoAgentChange(1)).rejects.toMatchObject({ code: 'agent_change' })
    await expect(api.agentHandedOver(1)).rejects.toMatchObject({ code: 'agent_entry' })
  })
})
