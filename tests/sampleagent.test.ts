import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Backend, BackendEvents } from '@/lib/api'
import { AGENT, agentFrom, type SampleAgent } from '@/lib/sample/agent'
import { createSampleBackend } from '@/lib/sample/backend'
import type { AgentLogEntry, ThreadAction, View } from '@/lib/types'

const MINUTE = 60_000
const HOUR = 60 * MINUTE

afterEach(() => vi.useRealTimers())

/** The sample mailbox with an agent's past, and what the window was told since. */
async function playing(agent: SampleAgent, pace = 0) {
  const api = createSampleBackend(Date.now(), { agent, pace })
  const heard: [keyof BackendEvents, unknown][] = []
  for (const event of [
    'agent-contact',
    'agents-changed',
    'agent-activity',
    'mail-changed',
  ] as const)
    await api.on(event, (payload) => void heard.push([event, payload]))
  return { api, heard }
}

/** The whole list, page by page as the window asks for it. */
async function listed(api: Backend) {
  const all: AgentLogEntry[] = []
  for (let before: number | null = null; ; before = all.at(-1)!.id) {
    const page = await api.agentLog(before)
    all.push(...page)
    if (!page.length) return all
  }
}

/** A change that was made, not one that was refused. */
const made = (entry: AgentLogEntry) => entry.tool === 'change' && !entry.refusal

const subjects = async (api: Backend, view: View) =>
  (await api.threads({ view, limit: 100 } as never)).items.map((thread) => thread.subject).sort()

/** The one change of this kind that the list holds for these conversations. */
function change(entries: AgentLogEntry[], type: ThreadAction['type'], ...ofSubjects: string[]) {
  const found = entries.filter(
    (entry) =>
      entry.tool === 'change' &&
      entry.change?.type === type &&
      ofSubjects.every((subject) =>
        entries.some(
          (other) =>
            other.call === entry.call && other.threads.some((thread) => thread.subject === subject),
        ),
      ),
  )
  expect(new Set(found.map((entry) => entry.call)).size).toBe(1)
  return found[0]!
}

describe('the address of the sample agent', () => {
  it('names a scenario, or none', () => {
    expect(agentFrom('#agent=changed')).toBe('changed')
    expect(agentFrom('#agent=notOffered')).toBe('notOffered')
    expect(agentFrom('#agent=notListening')).toBe('notListening')
    expect(agentFrom('#agent=something')).toBeUndefined()
    expect(agentFrom('#welcome')).toBeUndefined()
    expect(agentFrom('')).toBeUndefined()
  })
})

describe('what the sample agent says', () => {
  it('is what the app says of its tools, levels and limits', () => {
    expect(AGENT.tools.map((tool) => tool.name)).toEqual([
      'accounts',
      'categories',
      'search',
      'read',
      'change',
      'undo',
      'write_draft',
      'change_draft',
    ])
    expect(AGENT.levels).toEqual(['none', 'read', 'organise', 'draft'])
    expect(AGENT.limits).toMatchObject({ minutes: 10, changes: 500, changesBeforeReview: 2000 })
    expect(AGENT.refusals.change_draft.opened).toBe('The person has opened this draft.')
    expect(AGENT.withheld).toBe(
      'Mail with sign-in codes, password resets, passwords or keys is never included, so this list may be incomplete.',
    )
  })

  it('was handed the mail of the sample mailbox, by the same people', async () => {
    const api = createSampleBackend()
    const all = [
      ...(await api.threads({ view: 'inbox', limit: 100 } as never)).items,
      ...(await api.threads({ view: 'archive', limit: 100 } as never)).items,
      ...(await api.threads({ view: 'sent', limit: 100 } as never)).items,
      ...(await api.threads({ view: 'junk', limit: 100 } as never)).items,
    ]
    expect(all).toHaveLength(AGENT.mail.length)
    for (const { id } of all) {
      const handed = AGENT.mail[id - 1]
      // The app would hold this one back, so the sample never has an agent read it.
      if (!handed) continue
      const { summary, messages } = await api.thread(id)
      expect(handed.subject).toBe(summary.subject)
      expect(handed.messages.map(({ from, to, cc, text }) => ({ from, to, cc, text }))).toEqual(
        messages.map(({ from, to, cc, text }) => ({ from, to, cc, text })),
      )
      expect(handed.messages.map((message) => message.attachments)).toEqual(
        messages.map((message) =>
          message.attachments.map(({ filename, size }) => ({ name: filename, size })),
        ),
      )
    }
  })
})

describe('a package without agent access', () => {
  it('says so and refuses the switch', async () => {
    const { api } = await playing('notOffered')
    expect(await api.agentsState()).toEqual({
      offered: false,
      allowed: false,
      listening: false,
      notListening: null,
      helper: null,
      refused: 0,
      news: { agents: 0, name: null, read: 0, changed: 0 },
      waitForReview: false,
    })
    await expect(api.allowAgents(true)).rejects.toMatchObject({
      code: 'agents_not_offered',
      message: 'This package of Sortwren does not offer agent access yet.',
    })
    await api.allowAgents(false)
    expect((await api.agentsState()).allowed).toBe(false)
    expect(await api.agents()).toEqual([])
    expect(await api.agentLog(null)).toEqual([])
  })
})

describe('agent access that is on while nothing listens', () => {
  const another =
    'Another Sortwren on this computer already listens for agents. Quit it, then try again.'

  it('says that nothing listens, and why', async () => {
    const { api } = await playing('notListening')
    expect(await api.agentsState()).toMatchObject({
      offered: true,
      allowed: true,
      listening: false,
      notListening: another,
    })
    expect(await api.agents()).toMatchObject([{ name: 'Claude Code', inUse: false }])
  })

  it('has no reason to give once the switch is off, and cannot be switched on', async () => {
    const { api } = await playing('notListening')
    await api.allowAgents(false)
    expect(await api.agentsState()).toMatchObject({
      allowed: false,
      listening: false,
      notListening: null,
    })
    await expect(api.allowAgents(true)).rejects.toMatchObject({
      code: 'agents_running',
      message: another,
    })
    expect((await api.agentsState()).allowed).toBe(false)
  })

  it('is never reached by an agent that is added', async () => {
    const { api, heard } = await playing('notListening')
    const { agent } = await api.addAgent('Codex')
    await Promise.resolve()
    expect(heard).toEqual([])
    expect((await api.agents()).find(({ id }) => id === agent.id)).toMatchObject({ inUse: false })
  })

  it('listens in every other scenario whenever agents are allowed', async () => {
    for (const scenario of ['neverUsed', 'noContact', 'inUse', 'changed'] as const) {
      const { api } = await playing(scenario)
      expect(await api.agentsState()).toMatchObject({ listening: true, notListening: null })
      await api.allowAgents(false)
      expect(await api.agentsState()).toMatchObject({ listening: false, notListening: null })
      await api.allowAgents(true)
      expect(await api.agentsState()).toMatchObject({ listening: true, notListening: null })
    }
  })

  it('does not count a read whose answer never left, and cannot show it', async () => {
    const { api } = await playing('notListening')
    // Two reads are listed. Only one of them handed anything over.
    expect((await api.agentsState()).news).toEqual({
      agents: 1,
      name: 'Claude Code',
      read: 1,
      changed: 0,
    })
    const reads = (await listed(api)).filter((entry) => entry.tool === 'read')
    expect(reads.map((entry) => entry.returned)).toEqual([null, 2])
    const [unanswered, answered] = reads
    expect(unanswered!.threads[0]!.threadId).not.toBe(answered!.threads[0]!.threadId)
    await expect(api.agentHandedOver(unanswered!.id)).rejects.toMatchObject({
      code: 'agent_entry',
      message: AGENT.errors.noRead.message,
    })
    expect(await api.agentHandedOver(answered!.id)).toMatchObject({ given: 2, now: 2 })
  })
})

describe('an agent that was never used', () => {
  it('has access and no use', async () => {
    const { api } = await playing('neverUsed')
    expect((await api.agentsState()).allowed).toBe(true)
    expect(await api.agents()).toMatchObject([
      {
        name: 'Claude Code',
        paused: false,
        lastUsedAt: null,
        access: [{ accountId: 'work', level: 'read' }],
        inUse: false,
        changesStopped: null,
      },
    ])
    expect(await api.agentLog(null)).toEqual([])
  })

  it('has no access in a mailbox without the accounts of the sample', async () => {
    const api = createSampleBackend(Date.now(), { agent: 'changed', empty: true })
    expect((await api.agentsState()).allowed).toBe(true)
    expect(await api.agents()).toEqual([])
    expect(await api.agentLog(null)).toEqual([])
  })
})

describe('an agent that is added', () => {
  it('never reaches Sortwren where the sample says so', async () => {
    vi.useFakeTimers()
    for (const scenario of ['noContact', undefined] as const) {
      const api = createSampleBackend(Date.now(), { agent: scenario, pace: 700 })
      const contact = vi.fn()
      await api.on('agent-contact', contact)
      const { agent } = await api.addAgent('Claude Code')
      await vi.advanceTimersByTimeAsync(3 * MINUTE)
      expect(contact).not.toHaveBeenCalled()
      expect(await api.agents()).toMatchObject([{ id: agent.id, inUse: false, lastUsedAt: null }])
    }
    expect((await createSampleBackend(0, { agent: 'noContact' }).agentsState()).allowed).toBe(true)
  })

  it('reaches Sortwren after a moment in the others, and is in use', async () => {
    vi.useFakeTimers()
    const { api, heard } = await playing('neverUsed', 700)
    const { agent, key } = await api.addAgent('Codex')
    expect(key).toMatch(/^sortwren_agent_[0-9a-f]{64}$/)
    await vi.advanceTimersByTimeAsync(2000)
    expect(heard).toEqual([])
    await vi.advanceTimersByTimeAsync(1000)
    expect(heard).toEqual([
      ['agent-contact', agent.id],
      ['agents-changed', null],
    ])
    expect((await api.agents()).map(({ name, inUse }) => [name, inUse])).toEqual([
      ['Claude Code', false],
      ['Codex', true],
    ])
  })

  it('reaches Sortwren at once when nothing waits', async () => {
    const { api, heard } = await playing('inUse')
    const { agent } = await api.addAgent('Codex')
    await Promise.resolve()
    expect(heard).toContainEqual(['agent-contact', agent.id])
  })

  it('asks what is unread once it has access, and the window hears of it', async () => {
    const { api, heard } = await playing('neverUsed')
    const [claude] = await api.agents()
    const { agent } = await api.addAgent('Codex')
    await Promise.resolve()
    heard.length = 0
    // Nobody ran the command of this one, so it does nothing with more access.
    await api.setAgentLevel(claude!.id, 'home', 'read', true)
    await api.setAgentLevel(agent.id, 'work', 'read', true)
    await Promise.resolve()

    expect(heard).toEqual([['agent-activity', null]])
    const [entry, ...others] = await api.agentLog(null)
    expect(others).toEqual([])
    expect(entry).toMatchObject({
      agentName: 'Codex',
      accountId: 'work',
      tool: 'search',
      query: 'is:unread',
      returned: 5,
    })
    for (const { threadId } of entry!.threads)
      expect((await api.thread(threadId)).summary).toMatchObject({ unread: true })
    const codex = (await api.agents())[1]!
    expect(codex.lastUsedAt).toBe(entry!.at)

    // Once is enough: more access later starts nothing.
    await api.setAgentLevel(agent.id, 'home', 'read', true)
    await Promise.resolve()
    expect(heard).toHaveLength(1)
  })

  it('does not reach Sortwren once it is removed, paused or shut out', async () => {
    vi.useFakeTimers()
    const { api, heard } = await playing('neverUsed', 700)
    const removed = await api.addAgent('One')
    await api.removeAgent(removed.agent.id)
    const paused = await api.addAgent('Two')
    await api.pauseAgent(paused.agent.id, true)
    await vi.advanceTimersByTimeAsync(5000)
    await api.addAgent('Three')
    await api.allowAgents(false)
    await vi.advanceTimersByTimeAsync(5000)
    expect(heard).toEqual([])
  })

  it('comes back after a new key was made for it', async () => {
    const { api, heard } = await playing('inUse')
    const [claude] = await api.agents()
    expect(claude).toMatchObject({ inUse: true })
    const key = await api.renewAgentKey(claude!.id)
    expect(key).toMatch(/^sortwren_agent_[0-9a-f]{64}$/)
    await Promise.resolve()
    // It was used before, so this is no first contact.
    expect(heard).toEqual([
      ['agents-changed', null],
      ['agents-changed', null],
    ])
    expect((await api.agents())[0]!.inUse).toBe(true)
  })
})

describe('an agent in use', () => {
  it('is connected and has read a little', async () => {
    const { api } = await playing('inUse')
    const [claude] = await api.agents()
    expect(claude).toMatchObject({ name: 'Claude Code', inUse: true, changesStopped: null })
    expect(Date.now() - claude!.lastUsedAt!).toBeLessThan(MINUTE)
    const entries = await api.agentLog(null)
    expect(entries.map((entry) => entry.tool)).toEqual(['read', 'read', 'search', 'search'])
    expect(entries.every((entry) => entry.agentName === 'Claude Code')).toBe(true)
  })

  it('is sent away when it is paused, and all are when agents are shut out', async () => {
    const { api, heard } = await playing('inUse')
    const [claude] = await api.agents()
    await api.pauseAgent(claude!.id, true)
    expect(await api.agents()).toMatchObject([{ paused: true, inUse: false }])
    expect(heard).toEqual([['agents-changed', null]])
    await api.pauseAgent(claude!.id, false)
    expect(heard).toHaveLength(1)

    const other = await playing('inUse')
    await other.api.allowAgents(false)
    expect(await other.api.agents()).toMatchObject([{ inUse: false }])
    expect(other.heard).toEqual([['agents-changed', null]])
  })
})

describe('agents that have read and changed mail', () => {
  it('lists what they did in pages of 50, newest first', async () => {
    const { api } = await playing('changed')
    const first = await api.agentLog(null)
    expect(first).toHaveLength(50)
    const all = await listed(api)
    expect(all.length).toBeGreaterThan(50)
    expect(all.slice(0, 50)).toEqual(first)
    const ids = all.map((entry) => entry.id)
    expect(ids).toEqual([...ids].sort((a, b) => b - a))
    const times = all.map((entry) => entry.at)
    expect(times).toEqual([...times].sort((a, b) => b - a))
    expect(new Set(all.map((entry) => entry.tool))).toEqual(
      new Set(['search', 'read', 'change', 'undo', 'write_draft']),
    )
    expect((await api.agentsState()).refused).toBe(2)
  })

  it('lists only what the agent could have done, on the mail that is there', async () => {
    const { api } = await playing('changed')
    const agents = await api.agents()
    expect(agents.map(({ name, inUse }) => [name, inUse])).toEqual([
      ['Claude Code', false],
      ['Codex', false],
    ])
    const needs = { search: 'read', read: 'read', change: 'organise', undo: 'organise' } as const
    const junk = await subjects(api, 'junk')
    for (const entry of await listed(api)) {
      const agent = agents.find(({ id }) => id === entry.agentId)!
      expect(agent.name).toBe(entry.agentName)
      expect(entry.at).toBeGreaterThanOrEqual(agent.createdAt)
      expect(entry.at).toBeLessThanOrEqual(agent.lastUsedAt!)
      const level = agent.access.find(({ accountId }) => accountId === entry.accountId)?.level
      if (entry.refusal) expect(level).toBe('read')
      else {
        const needed = entry.tool === 'write_draft' ? 'draft' : needs[entry.tool as 'read']
        expect(AGENT.levels.indexOf(level!)).toBeGreaterThanOrEqual(AGENT.levels.indexOf(needed))
      }
      for (const { threadId, subject } of entry.threads) {
        const { summary, messages } = await api.thread(threadId)
        expect(summary).toMatchObject({ subject, accountId: entry.accountId })
        expect(junk).not.toContain(subject)
        expect(AGENT.mail[threadId - 1]).not.toBeNull()
        // Every plain word of a search is a whole word of what it found.
        const words = (entry.query ?? '').split(' ').filter((word) => !word.includes(':'))
        const text = [subject, ...messages.map((message) => message.text)].join(' ').toLowerCase()
        for (const word of words) expect(text).toMatch(new RegExp(`\\b${word}\\b`))
      }
      if (entry.tool === 'search') {
        expect(entry.returned).toBe(entry.threads.length)
        expect(JSON.parse(entry.filters!)).toHaveProperty('categoryId', null)
      }
    }
  })

  it('has one call in two accounts as an entry in each', async () => {
    const { api } = await playing('changed')
    const all = await listed(api)
    const both = all.filter((entry) => entry.query === 'receipt')
    expect(both.map((entry) => [entry.accountId, entry.returned])).toEqual([
      ['home', 0],
      ['work', 1],
    ])
    expect(both[0]!.call).toBe(both[1]!.call)
    const refusal = all.find((entry) => entry.refusal)!
    expect(refusal).toMatchObject({
      agentName: 'Codex',
      tool: 'write_draft',
      accountId: 'work',
      times: 4,
      threads: [],
      refusal: AGENT.refusals.write_draft.access,
    })
  })

  it('left the mail as the list says', async () => {
    const { api } = await playing('changed')
    expect(await subjects(api, 'archive')).toEqual([
      'Booking confirmed: two nights from 14 January',
      'Copy sign-off for the spring pages',
      'Maintenance on Sunday, 02:00 to 03:00 UTC',
      'Receipt for order 7719',
      'Signed NDA for your files',
      'Your parcel was left on your porch',
    ])
    expect(await subjects(api, 'trash')).toEqual([])
    const quote = (await api.thread(10)).summary
    expect(quote).toMatchObject({
      categoryId: 'clients',
      reason: { source: 'you', text: 'Claude Code put it here' },
      unread: false,
    })
    expect((await api.thread(2)).summary.unread).toBe(true)
    expect((await api.thread(8)).summary).toMatchObject({ unread: false, favourite: false })
  })

  it('undoes a change whole, and says the same when asked again', async () => {
    const { api, heard } = await playing('changed')
    const archived = change(await listed(api), 'archive', 'Copy sign-off for the spring pages')
    expect(archived.threads).toHaveLength(2)
    expect(archived.undone).toBeNull()

    const outcome = await api.undoAgentChange(archived.call)

    expect(outcome).toEqual({ type: 'undone', count: 2, of: 2 })
    expect(heard).toEqual([['mail-changed', null]])
    expect(await subjects(api, 'archive')).not.toContain('Copy sign-off for the spring pages')
    const after = change(await listed(api), 'archive', 'Copy sign-off for the spring pages')
    expect(after.undone).toMatchObject({ by: null, count: 2, byAgent: 0 })
    expect(await api.undoAgentChange(archived.call)).toEqual(outcome)
    expect(heard).toHaveLength(1)
  })

  it('undoes one call in two accounts in both', async () => {
    const { api } = await playing('changed')
    const parcel = 'Your parcel was left on your porch'
    const archived = change(await listed(api), 'archive', parcel)
    expect(await api.undoAgentChange(archived.call)).toEqual({ type: 'undone', count: 2, of: 2 })
    const entries = (await listed(api)).filter((entry) => entry.call === archived.call)
    expect(entries.map((entry) => [entry.accountId, entry.undone?.count])).toEqual([
      ['work', 1],
      ['home', 1],
    ])
    expect(await subjects(api, 'inbox')).toContain(parcel)
  })

  it('leaves what the person changed since, and says for how many it undid', async () => {
    const { api } = await playing('changed')
    const marked = change(await listed(api), 'markRead', 'Draft proposal v3')
    expect(marked.threads).toHaveLength(3)

    expect(await api.undoAgentChange(marked.call)).toEqual({ type: 'undone', count: 2, of: 3 })

    expect((await api.thread(8)).summary.unread).toBe(true)
    expect((await api.thread(10)).summary.unread).toBe(true)
    expect((await api.thread(2)).summary.unread).toBe(true)
    const after = change(await listed(api), 'markRead', 'Draft proposal v3')
    expect(after.undone).toMatchObject({ by: null, count: 2 })
  })

  it('undoes nothing when all of it has changed since, and keeps that in the list', async () => {
    const { api, heard } = await playing('changed')
    const starred = change(await listed(api), 'favourite', 'Draft proposal v3')
    expect(starred.undone).toBeNull()

    expect(await api.undoAgentChange(starred.call)).toEqual({ type: 'changed' })

    expect(heard).toEqual([])
    // Settled with nothing put back, so the list does not offer Undo again when it is loaded again.
    const settled = change(await listed(api), 'favourite', 'Draft proposal v3').undone
    expect(settled).toMatchObject({ by: null, count: 0, byAgent: 0 })
    expect(await api.undoAgentChange(starred.call)).toEqual({ type: 'changed' })
    expect(change(await listed(api), 'favourite', 'Draft proposal v3').undone).toEqual(settled)
  })

  it('undoes nothing that is more than 24 hours old', async () => {
    const { api, heard } = await playing('changed')
    const old = change(await listed(api), 'archive', 'Receipt for order 7719')
    expect(Date.now() - old.at).toBeGreaterThan(24 * HOUR)

    expect(await api.undoAgentChange(old.call)).toEqual({ type: 'tooOld' })

    expect(heard).toEqual([])
    expect(await subjects(api, 'archive')).toContain('Receipt for order 7719')
  })

  it('counts what the agent put back itself', async () => {
    const { api } = await playing('changed')
    const all = await listed(api)
    const trashed = change(all, 'delete', 'Four soups for short days')
    expect(trashed.undone).toMatchObject({ by: 'Claude Code', count: 1, byAgent: 1 })
    const undo = all.find((entry) => entry.tool === 'undo')!
    expect(undo.threads).toEqual(trashed.threads)
    expect(undo.at).toBe(trashed.undone!.at)
    expect(await api.undoAgentChange(trashed.call)).toEqual({ type: 'undone', count: 1, of: 1 })
  })

  it('undoes only a change that is listed', async () => {
    const { api } = await playing('changed')
    const all = await listed(api)
    const archived = change(all, 'archive', 'Copy sign-off for the spring pages')
    const search = all.find((entry) => entry.tool === 'search')!
    const gone = { code: 'agent_change', message: AGENT.errors.noChange.message }
    await expect(api.undoAgentChange(search.call)).rejects.toMatchObject(gone)
    await expect(api.undoAgentChange(99_999)).rejects.toMatchObject(gone)

    await api.clearAgentLog()

    expect(await api.agentLog(null)).toEqual([])
    await expect(api.undoAgentChange(archived.call)).rejects.toMatchObject(gone)
    expect(await subjects(api, 'archive')).toContain('Copy sign-off for the spring pages')
  })

  it('shows what a read handed over, and nothing for anything else', async () => {
    const { api } = await playing('changed')
    const all = await listed(api)
    const read = all.find((entry) => entry.tool === 'read' && entry.threads[0]!.threadId === 1)!

    const handed = await api.agentHandedOver(read.id)

    const { messages } = await api.thread(1)
    expect(handed).toMatchObject({
      subject: 'Contract redline, clause 7',
      category: 'Clients',
      replaced: 0,
      // How many messages that read handed over, and how many the conversation has now.
      given: messages.length,
      now: messages.length,
    })
    expect(handed.reason).toBeTruthy()
    expect(handed.messages.map(({ date, text }) => [date, text])).toEqual(
      messages.map(({ date, text }) => [date, text]),
    )
    expect(read).toMatchObject({ returned: messages.length, replaced: 0 })

    const other = all.find(made)!
    const noRead = { code: 'agent_entry', message: AGENT.errors.noRead.message }
    await expect(api.agentHandedOver(other.id)).rejects.toMatchObject(noRead)
    await expect(api.agentHandedOver(99_999)).rejects.toMatchObject(noRead)

    await api.apply([1], { type: 'delete' })
    await api.apply([1], { type: 'deleteForever' })
    await expect(api.agentHandedOver(read.id)).rejects.toMatchObject({ code: 'agent_mail_gone' })
  })

  it('keeps what a removed agent did, and drops what was in a removed account', async () => {
    const { api } = await playing('changed')
    const before = await listed(api)
    const [claude] = await api.agents()
    await api.removeAgent(claude!.id)
    expect(await listed(api)).toEqual(before)
    const archived = change(before, 'archive', 'Your parcel was left on your porch')

    await api.removeAccount('home')

    const after = await listed(api)
    expect(after.length).toBeLessThan(before.length)
    expect(after.every((entry) => entry.accountId === 'work')).toBe(true)
    // What is left of the change is in the account that is left.
    expect(await api.undoAgentChange(archived.call)).toEqual({ type: 'undone', count: 1, of: 1 })
  })
})

describe('an agent whose changes a limit holds back', () => {
  it('is shown as held back until a change of any size passes again', async () => {
    vi.useFakeTimers({ now: Date.now() })
    const { api } = await playing('paused')
    const [claude] = await api.agents()
    const all = await listed(api)
    const changes = all.filter(made)
    expect(changes).toHaveLength(50)
    const first = changes.at(-1)!
    expect(Date.now() - first.at).toBeLessThan(10 * MINUTE)
    // The settings ask for the largest change of one call, 50 conversations. So five of these
    // calls of 10 have to be 10 minutes old, while the agent's next call of 10 waits for one.
    const fifth = changes.at(-5)!
    expect(claude).toMatchObject({
      inUse: true,
      changesStopped: { type: 'until', at: fifth.at + 10 * MINUTE },
    })
    const time = new Date(first.at + 10 * MINUTE).toISOString().replace(/\.\d+Z$/, 'Z')
    expect(all[0]).toMatchObject({
      tool: 'change',
      times: 3,
      refusal: `This agent has changed as much as Sortwren allows in 10 minutes. Changing is possible again at ${time}.`,
    })
    // Looking at the list does not end this wait.
    expect((await api.agents())[0]!.changesStopped).toMatchObject({ type: 'until' })

    vi.setSystemTime(first.at + 10 * MINUTE)
    expect((await api.agents())[0]!.changesStopped).toMatchObject({ type: 'until' })
    vi.setSystemTime(fifth.at + 10 * MINUTE)
    expect((await api.agents())[0]!.changesStopped).toBeNull()
  })

  it('counts every conversation a call names, also one that was as asked already', async () => {
    const { api } = await playing('paused')
    const changes = (await listed(api)).filter(made)
    const sizes = changes.map((entry) => entry.threads.length).reverse()
    // Only the unread ones changed when all ten were marked read first.
    expect(sizes[0]).toBeLessThan(10)
    expect(sizes.slice(1).every((size) => size === 10)).toBe(true)
  })

  it('stops until the person has looked at the list, after 2,000 changes', async () => {
    const { api } = await playing('review')
    expect(await api.agents()).toMatchObject([{ inUse: false, changesStopped: { type: 'review' } }])

    const older = await api.agentLog(100)
    expect(older.length).toBeGreaterThan(0)
    expect((await api.agents())[0]!.changesStopped).toEqual({ type: 'review' })

    const first = await api.agentLog(null)
    expect(first[0]!.refusal).toBe(AGENT.refusals.change.stoppedForReview)
    expect((await api.agents())[0]!.changesStopped).toBeNull()
    const all = await listed(api)
    expect(all.filter(made)).toHaveLength(200)
    expect(all.filter(made).every((entry) => entry.threads.length)).toBe(true)
  })

  it('still lets the person undo', async () => {
    const { api } = await playing('paused')
    const last = (await listed(api)).find(made)!
    expect(last.change).toEqual({ type: 'markUnread' })
    expect(await api.undoAgentChange(last.call)).toEqual({ type: 'undone', count: 10, of: 10 })
    expect((await api.counts(null)).inboxUnread).toBeLessThan(10)
  })
})
