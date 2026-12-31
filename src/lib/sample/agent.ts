import { AGENT_LOG_PAGE, type Backend, type BackendEvents } from '../api'
import type * as T from '../types'
import recorded from './agent.json'
import { clone, fail, type Stored } from './shared'

/** What the app says and what it allows, as `agent.json` holds it. */
export interface AgentFacts {
  /** The eight tools: the name, and what an agent is told it does. */
  tools: { name: string; does: string; readOnly: boolean }[]
  /** The ways an agent may change conversations, as it names them. */
  actions: string[]
  /** From no access to the most. */
  levels: T.AgentLevel[]
  limits: {
    /** The time the next four count over. */
    minutes: number
    searches: number
    reads: number
    changes: number
    drafts: number
    changesBeforeReview: number
    undoHours: number
    /** How many entries the list keeps. */
    listed: number
  }
  keyBegins: string
  keyDigits: number
  mailIsData: string
  instructions: string
  /** The sentence every search result carries. */
  withheld: string
  /** Why a conversation is in the category an agent chose, with `{agent}` for its name. */
  putHere: string
  /** What an agent is told when it is refused, with `{time}` where a time is named. */
  refusals: Record<'gate' | T.AgentTool, Record<string, string>>
  /** What the settings are told when a call of theirs fails. */
  errors: Record<
    | 'notOffered'
    | 'nameMissing'
    | 'nameTooLong'
    | 'nameTaken'
    | 'noAgent'
    | 'noAccount'
    | 'noConsent'
    | 'noChange'
    | 'noRead'
    | 'mailGone'
    | 'notListening',
    { code: string; message: string }
  >
  /** What an agent is handed of each sample thread, in their order. `null`: nothing, ever. */
  mail: (T.AgentHandedOver | null)[]
}

/**
 * Recorded from the app's own code, so the sample cannot say something the app does not. Never edit
 * it by hand; see src-tauri/src/tests/agents/sample.rs.
 */
export const AGENT = recorded as unknown as AgentFacts

/**
 * What `/#agent=<name>` plays with `pnpm dev`. Without one, agent access is off and no agent ever
 * answers, as nothing listens.
 */
const SCENARIOS = [
  /** An agent was added and has not run its command yet. */
  'neverUsed',
  /** Agent access is on. An agent that is added never reaches Sortwren. */
  'noContact',
  /** An agent is connected and has read a little. */
  'inUse',
  /** Two agents have searched, read, changed and drafted. Every outcome of Undo is in the list. */
  'changed',
  /** An agent changed as much as 10 minutes allow. Its changes wait. */
  'paused',
  /** An agent changed as much as is allowed before the person has looked at the list. */
  'review',
  /** A package that has no agent access, as from a store. */
  'notOffered',
  /** Agent access is on, and nothing listens: another Sortwren on the computer does already. */
  'notListening',
] as const

export type SampleAgent = (typeof SCENARIOS)[number]

/** Reads the address of the page. */
export function agentFrom(hash: string): SampleAgent | undefined {
  const name = hash.replace('#agent=', '')
  return SCENARIOS.find((scenario) => scenario === name)
}

type Calls = Pick<
  Backend,
  | 'agentsState'
  | 'allowAgents'
  | 'agents'
  | 'addAgent'
  | 'pauseAgent'
  | 'renewAgentKey'
  | 'removeAgent'
  | 'setAgentLevel'
  | 'agentLog'
  | 'undoAgentChange'
  | 'clearAgentLog'
  | 'agentHandedOver'
>

/** What the sample mailbox lets its agents see and do. */
export interface Desk {
  /** When the sample began. What agents did before is told from here. */
  now: number
  /** The time in milliseconds that one step takes. Without it nothing waits. */
  pace: number
  accounts: () => T.Account[]
  categories: () => T.Category[]
  /** The mail itself, not a copy. */
  threads: Map<number, Stored>
  act: (stored: Stored, action: T.ThreadAction) => void
  tell: <K extends keyof BackendEvents>(event: K, payload: BackendEvents[K]) => void
}

const MINUTE = 60_000
const HOUR = 60 * MINUTE
const DAY = 24 * HOUR
const WINDOW = AGENT.limits.minutes * MINUTE

/** Where the helper is in the Mac app. The sample mailbox starts nothing. */
const HELPER = '/Applications/Sortwren.app/Contents/MacOS/sortwren-mcp'

/** Made up, and shaped like a real one. Nothing listens, so it opens nothing. */
const sampleKey = (count: number) =>
  AGENT.keyBegins +
  '5a3c9e17b2d46f80'.repeat(4).slice(0, AGENT.keyDigits - 4) +
  count.toString(16).padStart(4, '0')

const folded = (name: string) => name.trim().split(/\s+/).join(' ').toLowerCase()

/** What the app takes for a space at the ends of a name. Not the mark U+FEFF, which never shows. */
const SPACE =
  '[\\t\\n\\v\\f\\r \\u0085\\u00a0\\u1680\\u2000-\\u200a\\u2028\\u2029\\u202f\\u205f\\u3000]+'
const ENDS = new RegExp(`^${SPACE}|${SPACE}$`, 'g')
/** The most conversations one call of `change` takes, as the app has it. */
const CALL = 50
/** A character that breaks the line, does not show or turns the text around, as the app has it. */
const HIDDEN = /[\p{Cc}\u2028\u2029\u200b-\u200f\u202a-\u202e\u2066-\u2069\ufeff]/u

const failAs = ({ code, message }: { code: string; message: string }) => fail(code, message)

/** A time as an agent reads it: `2026-12-29T09:30:00Z`. */
const told = (at: number) => new Date(at).toISOString().replace(/\.\d+Z$/, 'Z')

/** What a search was narrowed by, as the app keeps it. */
const filters = (set: { place?: string; unread?: boolean } = {}) =>
  JSON.stringify({ place: null, categoryId: null, unread: null, after: null, before: null, ...set })

/** What of a conversation a change sets, and an undo puts back unless it was set again. */
type Property = 'read' | 'favourite' | 'place' | 'category'

const PROPERTY: Record<T.ThreadAction['type'], Property | null> = {
  markRead: 'read',
  markUnread: 'read',
  favourite: 'favourite',
  unfavourite: 'favourite',
  archive: 'place',
  delete: 'place',
  moveToInbox: 'place',
  snooze: 'place',
  unsnooze: 'place',
  categorize: 'category',
  // No agent can ask for these.
  junk: null,
  deleteForever: null,
}

const kept = ({ view, detail: { summary } }: Stored, property: Property): string =>
  JSON.stringify(
    {
      read: summary.unread,
      favourite: summary.favourite,
      place: [view, summary.snoozedUntil],
      category: [summary.categoryId, summary.reason],
    }[property],
  )

/** One conversation of a change that can still be put back. */
interface Left {
  threadId: number
  accountId: string
  before: string
  after: string
}

interface Change {
  at: number
  property: Property
  left: Left[]
}

interface Known extends T.Agent {
  inUse: boolean
  /** Conversations in the changes it asked for, with their times. */
  counted: { at: number; amount: number }[]
  /** The same since the person last opened the list. */
  sinceReview: number
}

/**
 * Agents in memory, with what `Core` and the store check. A scenario plays what agents did before
 * the sample began, on the sample's own mail: what the list says was archived is in the archive,
 * and Undo puts it back. Nothing is sent anywhere, and no agent is behind any of it.
 */
export function createAgents(
  desk: Desk,
  scenario?: SampleAgent,
): { calls: Calls; accountRemoved(id: string): void } {
  const offered = scenario !== 'notOffered'
  /** Why nothing listens while the switch is on, where the sample plays that. */
  const inTheWay = scenario === 'notListening' ? AGENT.errors.notListening : null
  /** Whether an agent that is added reaches Sortwren, as after its command was run. */
  const answers = !!scenario && offered && scenario !== 'noContact' && !inTheWay
  let allowed = !!scenario && offered
  let agents: Known[] = []
  let log: T.AgentLogEntry[] = []
  const changes = new Map<number, Change>()
  let refused = 0
  let nextId = 1
  let nextEntry = 1
  /** The newest entry when the person last opened the list. */
  let reviewed = 0
  let keys = 0

  const one = (id: number) =>
    agents.find((agent) => agent.id === id) ?? failAs(AGENT.errors.noAgent)
  const subject = (threadId: number) => desk.threads.get(threadId)!.detail.summary.subject
  const accountOf = (threadId: number) => desk.threads.get(threadId)!.detail.summary.accountId
  const hasAccount = (id: string) => desk.accounts().some((account) => account.id === id)

  /** Ends its connection. The window is told when that changes what it shows. */
  const sendAway = (agent: Known) => {
    if (!agent.inUse) return
    agent.inUse = false
    desk.tell('agents-changed', null)
  }

  /**
   * Why the largest change of one call would be refused now, as the store works it out for the
   * settings.
   */
  const stopped = (agent: Known, now: number): T.AgentStop | null => {
    if (agent.sinceReview + CALL > AGENT.limits.changesBeforeReview) return { type: 'review' }
    const recent = agent.counted.filter(({ at }) => at > now - WINDOW)
    let wouldBe = recent.reduce((sum, { amount }) => sum + amount, CALL)
    if (wouldBe <= AGENT.limits.changes) return null
    for (const { at, amount } of recent) {
      wouldBe -= amount
      if (wouldBe <= AGENT.limits.changes) return { type: 'until', at: at + WINDOW }
    }
    return { type: 'until', at: now + WINDOW }
  }

  /** Lists one thing an agent did in one account. The first entry of a call names the call. */
  const list = (
    agent: Known,
    at: number,
    tool: T.AgentTool,
    accountId: string,
    threadIds: number[],
    more: Partial<T.AgentLogEntry> = {},
    call?: number,
  ) => {
    const id = nextEntry++
    const entry: T.AgentLogEntry = {
      id,
      call: call ?? id,
      at,
      agentId: agent.id,
      agentName: agent.name,
      accountId,
      tool,
      threads: threadIds.map((threadId) => ({ threadId, subject: subject(threadId) })),
      query: null,
      filters: null,
      returned: null,
      replaced: null,
      change: null,
      undoToken: null,
      undone: null,
      refusal: null,
      times: 1,
      ...more,
    }
    log.unshift(entry)
    agent.lastUsedAt = at
    return entry
  }

  /** One entry in each of these accounts, for the conversations that are in it. */
  const listIn = (
    agent: Known,
    at: number,
    tool: T.AgentTool,
    accountIds: string[],
    threadIds: number[],
    more: (inAccount: number[]) => Partial<T.AgentLogEntry>,
  ) => {
    let call: number | undefined
    for (const accountId of accountIds) {
      const inAccount = threadIds.filter((threadId) => accountOf(threadId) === accountId)
      call = list(agent, at, tool, accountId, inAccount, more(inAccount), call).call
    }
    return call!
  }

  const accountsOf = (threadIds: number[]) => [...new Set(threadIds.map(accountOf))]

  /**
   * Puts back what is left of a change: each conversation that is still as the change left it. The
   * others have changed since and stay. Returns how many were put back in each account.
   */
  const putBack = (change: Change) => {
    const back = new Map<string, number[]>()
    for (const { threadId, accountId, before, after } of change.left) {
      const stored = desk.threads.get(threadId)
      if (!stored || kept(stored, change.property) !== after) continue
      const { summary } = stored.detail
      const was: unknown = JSON.parse(before)
      if (change.property === 'read') desk.act(stored, { type: was ? 'markUnread' : 'markRead' })
      else if (change.property === 'favourite') summary.favourite = was as boolean
      else if (change.property === 'place')
        [stored.view, summary.snoozedUntil] = was as [T.View, number | null]
      else [summary.categoryId, summary.reason] = was as [string | null, T.SortReason | null]
      back.set(accountId, [...(back.get(accountId) ?? []), threadId])
    }
    change.left = []
    return back
  }

  /** Notes on the entries of a change what was put back, by an agent or by the person. */
  const noteUndone = (call: number, back: Map<string, number[]>, by: Known | null, at: number) => {
    for (const entry of log) {
      const count = back.get(entry.accountId ?? '')?.length
      if (entry.call !== call || entry.tool !== 'change' || !count) continue
      entry.undone = {
        at,
        by: by?.name ?? entry.undone?.by ?? null,
        count: (entry.undone?.count ?? 0) + count,
        byAgent: (entry.undone?.byAgent ?? 0) + (by ? count : 0),
      }
    }
  }

  /** What an agent did before the sample began. Each step is what the tool of its name does. */
  const play = {
    add(name: string, daysAgo: number, access: Record<string, T.AgentLevel>): Known {
      const agent: Known = {
        id: nextId++,
        name,
        paused: false,
        createdAt: desk.now - daysAgo * DAY,
        lastUsedAt: null,
        access: Object.entries(access)
          .filter(([accountId]) => hasAccount(accountId))
          .map(([accountId, level]) => ({ accountId, level })),
        inUse: false,
        counted: [],
        sinceReview: 0,
      }
      agents.push(agent)
      return agent
    },
    /** A search finds what the script says it found. A test holds the script to the mail. */
    search(agent: Known, at: number, query: string, found: number[], narrowed = filters()) {
      const everywhere = agent.access.filter(({ level }) => level !== 'none')
      listIn(
        agent,
        at,
        'search',
        everywhere.map(({ accountId }) => accountId),
        found,
        (inAccount) => ({ query, filters: narrowed, returned: inAccount.length, replaced: 0 }),
      )
    },
    /** Not `answered`: the read is listed, and its answer never left. Nothing was handed over. */
    read(agent: Known, at: number, threadId: number, answered = true) {
      const { messages } = desk.threads.get(threadId)!.detail
      const replaced = AGENT.mail[threadId - 1]?.replaced ?? 0
      const handed = answered ? { returned: messages.length, replaced } : {}
      list(agent, at, 'read', accountOf(threadId), [threadId], handed)
    },
    change(agent: Known, at: number, threadIds: number[], action: T.ThreadAction): number {
      const property = PROPERTY[action.type]!
      const left: Left[] = []
      for (const threadId of threadIds) {
        const stored = desk.threads.get(threadId)!
        const before = kept(stored, property)
        desk.act(stored, action)
        const { summary } = stored.detail
        if (action.type === 'categorize')
          summary.reason = {
            source: 'you',
            text: AGENT.putHere.replace('{agent}', agent.name),
            ruleId: null,
          }
        const after = kept(stored, property)
        if (after !== before) left.push({ threadId, accountId: summary.accountId, before, after })
      }
      agent.counted.push({ at, amount: threadIds.length })
      agent.sinceReview += threadIds.length
      const undoToken = `agent-undo-${nextEntry}`
      const call = listIn(
        agent,
        at,
        'change',
        accountsOf(threadIds),
        left.map(({ threadId }) => threadId),
        () => ({ change: clone(action), undoToken }),
      )
      changes.set(call, { at, property, left })
      return call
    },
    undo(agent: Known, at: number, call: number) {
      const back = putBack(changes.get(call)!)
      noteUndone(call, back, agent, at)
      const all = [...back.values()].flat()
      listIn(agent, at, 'undo', [...back.keys()], all, () => ({}))
    },
    draft(agent: Known, at: number, threadId: number) {
      list(agent, at, 'write_draft', accountOf(threadId), [threadId])
    },
    refuse(agent: Known, at: number, tool: T.AgentTool, accountId: string, why: string, times = 1) {
      list(agent, at, tool, accountId, [], { refusal: why, times })
    },
    /** What the person did in the window meanwhile. It is not listed. */
    person(threadIds: number[], action: T.ThreadAction) {
      for (const threadId of threadIds) desk.act(desk.threads.get(threadId)!, action)
    },
  }

  /** The conversations of the work account that are in the inbox, oldest first. */
  const workInbox = () =>
    [...desk.threads.values()]
      .filter((s) => s.view === 'inbox' && s.detail.summary.accountId === 'work')
      .map((s) => s.detail.summary.id)
      .reverse()

  /** Marks the same ten conversations read and unread in turn: what a program in a loop does. */
  const loop = (agent: Known, calls: number, from: number, every: number) => {
    const ten = workInbox().slice(0, 10)
    for (let n = 0; n < calls; n++)
      play.change(agent, desk.now - from + n * every, ten, {
        type: n % 2 ? 'markUnread' : 'markRead',
      })
    return desk.now - from
  }

  const scripts: Record<SampleAgent, () => void> = {
    notOffered() {},
    noContact() {},
    notListening() {
      const claude = play.add('Claude Code', 2, { work: 'read' })
      play.search(claude, desk.now - 20 * HOUR, 'from:priya contract', [1])
      play.read(claude, desk.now - 20 * HOUR + 5000, 1)
      // Sortwren was quit while it answered this one.
      play.read(claude, desk.now - 20 * HOUR + 9000, 3, false)
    },
    neverUsed() {
      play.add('Claude Code', 3, { work: 'read' })
    },
    inUse() {
      const claude = play.add('Claude Code', 2, { work: 'organise', home: 'read' })
      play.search(claude, desk.now - 4 * MINUTE, 'from:priya contract', [1])
      play.read(claude, desk.now - 4 * MINUTE + 5000, 1)
      play.read(claude, desk.now - 20_000, 17)
      claude.inUse = true
    },
    changed() {
      const ago = (hours: number) => desk.now - hours * HOUR
      const claude = play.add('Claude Code', 6, { work: 'draft', home: 'organise' })
      const codex = play.add('Codex', 2, { work: 'read' })
      refused = 2
      // Five days of looking things up, so that the list has older pages.
      const looked: [string, number][] = [
        ['booking', 4],
        ['from:dana', 11],
        ['proposal', 8],
        ['statement', 7],
        ['has:attachment nda', 17],
        ['maintenance', 16],
      ]
      for (let n = 0; n < 24; n++) {
        const [query, threadId] = looked[n % looked.length]!
        const at = ago(130 - n * 4)
        play.search(claude, at, query, [threadId])
        play.read(claude, at + 20_000, threadId)
      }
      // More than a day ago: Undo has ended for it.
      play.search(claude, ago(30), 'receipt', [13])
      play.change(claude, ago(30) + 30_000, [13], { type: 'archive' })
      play.read(codex, ago(27), 16)
      play.change(claude, ago(22), [10], {
        type: 'categorize',
        categoryId: 'clients',
        learn: false,
      })
      // The person took the star away again, so nothing of this is left to undo.
      play.change(claude, ago(21), [8], { type: 'favourite' })
      play.person([8], { type: 'unfavourite' })
      play.read(claude, ago(5) - MINUTE, 3)
      play.draft(claude, ago(5), 3)
      play.refuse(
        codex,
        ago(5) + 9 * MINUTE,
        'write_draft',
        'work',
        AGENT.refusals.write_draft.access!,
        4,
      )
      // The person marked one of the three unread again.
      play.change(claude, ago(4), [2, 8, 10], { type: 'markRead' })
      play.person([2], { type: 'markUnread' })
      play.change(claude, ago(2), [11, 12], { type: 'archive' })
      // In two accounts at once: one call, an entry in each.
      play.change(claude, ago(1.5), [9, 16], { type: 'archive' })
      // The agent took this one back itself.
      const trashed = play.change(claude, ago(1), [14], { type: 'delete' })
      play.undo(claude, ago(1) + 2 * MINUTE, trashed)
      play.search(claude, ago(1) + 20 * MINUTE, 'invoice', [2], filters({ unread: true }))
      play.read(claude, ago(1) + 21 * MINUTE, 2)
      play.read(claude, desk.now - 2 * MINUTE, 1)
    },
    paused() {
      const claude = play.add('Claude Code', 1, { work: 'organise' })
      play.search(claude, desk.now - 4 * MINUTE, 'is:unread', [1, 2, 3, 8, 10])
      const calls = AGENT.limits.changes / 10
      const first = loop(claude, calls, 3 * MINUTE, 3000)
      const why = AGENT.refusals.change.stoppedUntil!.replace('{time}', told(first + WINDOW))
      play.refuse(claude, desk.now - 25_000, 'change', 'work', why, 3)
      claude.inUse = true
    },
    review() {
      const claude = play.add('Claude Code', 1, { work: 'organise' })
      // Slowly enough that 10 minutes never hold too many.
      loop(claude, AGENT.limits.changesBeforeReview / 10, 52 * MINUTE, 15_000)
      play.refuse(
        claude,
        desk.now - MINUTE,
        'change',
        'work',
        AGENT.refusals.change.stoppedForReview!,
        2,
      )
    },
  }
  // A mailbox without the sample's two accounts has nothing an agent could have worked on.
  if (scenario && hasAccount('work') && hasAccount('home')) scripts[scenario]()

  /** The agent's command was run: it has reached Sortwren, and stays connected. */
  const reach = (id: number) => {
    const agent = agents.find((known) => known.id === id)
    if (!agent || !allowed || agent.paused || agent.inUse) return
    agent.inUse = true
    // Only the first time: an agent that was used before is known to work.
    if (agent.lastUsedAt === null) desk.tell('agent-contact', id)
    desk.tell('agents-changed', null)
  }
  /**
   * The first thing an agent does with its first access: it asks what is unread. This is the one
   * thing an agent does while the sample runs, so that the window hears of it.
   */
  const look = (id: number) => {
    const agent = agents.find((known) => known.id === id)
    if (!agent || !allowed || agent.paused || !agent.inUse) return
    const may = agent.access.filter(({ level }) => level !== 'none')
    const found = [...desk.threads.values()]
      .filter(({ view, detail: { summary } }) => {
        const within = view !== 'junk' && view !== 'trash' && AGENT.mail[summary.id - 1]
        return within && summary.unread && may.some((a) => a.accountId === summary.accountId)
      })
      .map((s) => s.detail.summary.id)
    play.search(agent, Date.now(), 'is:unread', found)
    desk.tell('agent-activity', null)
  }
  /** After a few steps, as a person needs to paste a command. Without a pace, at once. */
  const soon = (does: (id: number) => void, id: number) => {
    if (!answers) return
    if (desk.pace) setTimeout(() => does(id), 4 * desk.pace)
    else void Promise.resolve().then(() => does(id))
  }

  /** What agents read and changed since the person last opened the list, as the store counts it. */
  const news = (): T.AgentNews => {
    // A read whose answer never left handed nothing over.
    const done = (entry: T.AgentLogEntry) => entry.tool !== 'read' || entry.returned !== null
    const since = log.filter((entry) => entry.id > reviewed && !entry.refusal && done(entry))
    const did = (tool: T.AgentTool) => since.filter((entry) => entry.tool === tool)
    const conversations = (entries: T.AgentLogEntry[]) =>
      new Set(entries.flatMap((entry) => entry.threads.map(({ threadId }) => threadId))).size
    const both = [...did('read'), ...did('change')].filter((entry) => entry.threads.length)
    const who = new Set(both.map((entry) => entry.agentId)).size
    return {
      agents: who,
      name: who === 1 ? both.reduce((a, b) => (b.id > a.id ? b : a)).agentName : null,
      read: conversations(did('read')),
      changed: conversations(did('change')),
    }
  }

  const calls: Calls = {
    agentsState: async () => ({
      offered,
      allowed,
      helper: offered ? HELPER : null,
      refused,
      listening: allowed && !inTheWay,
      notListening: allowed && inTheWay ? inTheWay.message : null,
      news: news(),
      // No scenario fills the list with more than it keeps.
      waitForReview: false,
    }),
    allowAgents: async (on) => {
      if (on && !offered) failAs(AGENT.errors.notOffered)
      // As the app: the switch does not say on when nothing can listen.
      if (on && inTheWay) failAs(inTheWay)
      allowed = on
      if (!on) agents.forEach(sendAway)
    },
    agents: async () =>
      clone(
        agents.map((agent): T.AgentStatus => {
          const { id, name, paused, createdAt, lastUsedAt, access, inUse } = agent
          const changesStopped = stopped(agent, Date.now())
          // No scenario fills the list with more than it keeps.
          const workStopped = false
          const status = { id, name, paused, createdAt, lastUsedAt, access, inUse }
          return { ...status, changesStopped, workStopped }
        }),
      ),
    addAgent: async (given) => {
      const name = given.replace(ENDS, '')
      if (!name) failAs(AGENT.errors.nameMissing)
      if ([...name].length > 40 || HIDDEN.test(name)) failAs(AGENT.errors.nameTooLong)
      if (agents.some((agent) => folded(agent.name) === folded(name)))
        failAs(AGENT.errors.nameTaken)
      const agent: T.Agent = {
        id: nextId++,
        name,
        paused: false,
        createdAt: Date.now(),
        lastUsedAt: null,
        access: [],
      }
      agents.push({ ...clone(agent), inUse: false, counted: [], sinceReview: 0 })
      soon(reach, agent.id)
      return { agent, key: sampleKey(++keys) }
    },
    pauseAgent: async (id, paused) => {
      const agent = one(id)
      agent.paused = paused
      if (paused) sendAway(agent)
    },
    renewAgentKey: async (id) => {
      sendAway(one(id))
      // The new command is run like the first.
      soon(reach, id)
      return sampleKey(++keys)
    },
    removeAgent: async (id) => {
      one(id)
      agents = agents.filter((agent) => agent.id !== id)
    },
    setAgentLevel: async (id, accountId, level, consent) => {
      const agent = one(id)
      if (!hasAccount(accountId)) failAs(AGENT.errors.noAccount)
      const agreed = agent.access.find((access) => access.accountId === accountId)
      if (agreed) agreed.level = level
      else if (level !== 'none') {
        if (!consent) failAs(AGENT.errors.noConsent)
        agent.access.push({ accountId, level })
        if (agent.lastUsedAt === null) soon(look, id)
      }
    },
    agentLog: async (before) => {
      // The first page is the person's look at the list.
      if (before === null) {
        for (const agent of agents) agent.sinceReview = 0
        reviewed = nextEntry - 1
      }
      return clone(
        log.filter((entry) => before === null || entry.id < before).slice(0, AGENT_LOG_PAGE),
      )
    },
    undoAgentChange: async (call) => {
      const change = changes.get(call) ?? failAs(AGENT.errors.noChange)
      const now = Date.now()
      if (change.at < now - AGENT.limits.undoHours * HOUR) return { type: 'tooOld' }
      const back = putBack(change)
      noteUndone(call, back, null, now)
      if (back.size) desk.tell('mail-changed', null)
      const entries = log.filter((entry) => entry.call === call && entry.tool === 'change')
      // Nothing was left of it, so the list keeps it as settled and does not offer Undo again.
      if (!back.size)
        for (const entry of entries) entry.undone ??= { at: now, by: null, count: 0, byAgent: 0 }
      const count = entries.reduce((sum, entry) => sum + (entry.undone?.count ?? 0), 0)
      const of = entries.reduce((sum, entry) => sum + entry.threads.length, 0)
      return count ? { type: 'undone', count, of } : { type: 'changed' }
    },
    clearAgentLog: async () => {
      log = []
      changes.clear()
    },
    agentHandedOver: async (entryId) => {
      const entry = log.find(({ id }) => id === entryId)
      // Only a read whose answer left handed anything over.
      const given = entry?.tool === 'read' && !entry.refusal ? entry.returned : null
      const threadId = given === null ? null : entry?.threads[0]?.threadId
      const handed = threadId ? AGENT.mail[threadId - 1] : null
      if (given === null || !threadId || !handed) return failAs(AGENT.errors.noRead)
      const stored = desk.threads.get(threadId) ?? failAs(AGENT.errors.mailGone)
      const { summary, messages } = stored.detail
      const category = desk.categories().find(({ id }) => id === summary.categoryId)
      return clone({
        ...handed,
        category: category?.name ?? null,
        reason: summary.reason?.text ?? null,
        messages: handed.messages.map((message, i) => ({ ...message, date: messages[i]!.date })),
        given,
        now: handed.messages.length,
      })
    },
  }
  return {
    calls,
    accountRemoved: (id) => {
      for (const agent of agents)
        agent.access = agent.access.filter((access) => access.accountId !== id)
      log = log.filter((entry) => entry.accountId !== id)
      for (const change of changes.values())
        change.left = change.left.filter(({ accountId }) => accountId !== id)
    },
  }
}
