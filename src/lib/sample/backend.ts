import { AI_LOG_PAGE, type Backend, type BackendEvents } from '../api'
import type * as T from '../types'
import { createAgents, type SampleAgent } from './agent'
import { type AddingAccounts, createFirstRun } from './firstrun'
import { PRESETS, presetFor } from './presets'
import { FACTS, type ProviderFacts, SAMPLE_THREADS } from './mail'
import { reply } from './reply'
import { buildMessageRequest, buildRequest, isWriting } from './request'
import { clone, fail, gone, type Stored } from './shared'
import { createSorting } from './sorting'
import { createUndo, kept, PROPERTY } from './undo'
import { createUpdates, type SampleUpdate } from './updates'

const HOUR = 3_600_000

/** The first line or two, as the store keeps it for the list. */
const snippet = (text: string) => {
  const lines = text.split('\n').filter((line) => !line.trimStart().startsWith('>'))
  const words = [...lines.join(' ').trim().replace(/\s+/g, ' ')]
  return words.length > 200 ? `${words.slice(0, 200).join('').trimEnd()}…` : words.join('')
}

const PROVIDERS = Object.fromEntries(
  FACTS.providers.map((facts) => [facts.provider, facts]),
) as Record<T.AiProvider, ProviderFacts>

export interface SampleOptions {
  /** Starts without an account, as for a new person. One can then be added. */
  empty?: boolean
  /** Milliseconds between two steps of adding an account or of an update. Without it nothing waits. */
  pace?: number
  /** What updates look like at the start. */
  update?: SampleUpdate
  /**
   * What agents have done at the start. With any but `noContact`, `notOffered` and
   * `notListening`, an agent that is added reaches Sortwren four steps later, and asks what is
   * unread four steps after it first gets access to an account.
   */
  agent?: SampleAgent
}

/** The full mailbox is only looked at. An account of one's own would not fit in it. */
const REFUSES_ACCOUNTS: AddingAccounts = {
  testAccount: async () =>
    fail('sample', 'This is the sample mailbox, so it cannot connect to a server.'),
  addAccount: async () =>
    fail('sample', 'This is the sample mailbox, so it cannot add an account.'),
}

/** An in-memory mailbox. It makes no network requests and keeps nothing. */
export function createSampleBackend(now = Date.now(), options: SampleOptions = {}): Backend {
  const handlers = new Map<keyof BackendEvents, Set<(payload: never) => void>>()
  const emit = <K extends keyof BackendEvents>(event: K, payload: BackendEvents[K]) =>
    handlers.get(event)?.forEach((handler) => handler(payload as never))

  const account = (id: string, provider: T.MailProvider, email: string): T.Account => ({
    id,
    provider,
    email,
    displayName: 'Sam Okafor',
    username: email,
    imap: { host: 'imap.example.com', port: 993, tls: 'implicit' },
    smtp: { host: 'smtp.example.com', port: 465, tls: 'implicit' },
    signature: id === 'work' ? 'Sam Okafor\nOkafor Design' : 'Sam',
    aiAutoSort: false,
    aiAutoSortProvider: null,
    createdAt: now - 90 * 24 * HOUR,
  })
  let accounts = options.empty
    ? []
    : [
        account('work', 'fastmail', 'sam@okafor.example'),
        account('home', 'icloud', 'sam.okafor@postbox.example'),
      ]
  const me = (id: string) => accounts.find((a) => a.id === id) ?? gone('account')
  const syncs = new Map<string, T.SyncState>(
    accounts.map(({ id: accountId }) => [
      accountId,
      { accountId, phase: 'idle', lastSuccess: now - 60_000, message: null },
    ]),
  )
  const report = (accountId: string, phase: T.SyncState['phase']) => {
    const lastSuccess = phase === 'idle' ? Date.now() : (syncs.get(accountId)?.lastSuccess ?? null)
    const state = { accountId, phase, lastSuccess, message: null }
    syncs.set(accountId, state)
    emit('sync-state', { ...state })
  }
  let settings: T.Settings = {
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
    automaticUpdateChecks: options.update?.startsWith('question') ? null : false,
  }
  let nextId = 1000
  let messageId = 1
  let attachmentId = 1
  const threads = new Map<number, Stored>()
  const newId = () => nextId++
  const sorting = createSorting(threads, (id) => me(id).email, newId)
  const undos = createUndo(threads, sorting, newId)

  /** Stores a sample thread as mail of this account, sorted as the app sorts it. */
  const receive = (index: number, account: T.Account) => {
    const s = SAMPLE_THREADS[index]!
    const id = index + 1
    const owner: T.Address = { name: account.displayName || null, email: account.email }
    const last = now - s.hoursAgo * HOUR
    const sorted = FACTS.sorted[index] ?? null
    const messages = s.messages.map((raw, i): T.Message => {
      const mine = raw.startsWith('> ')
      const final = i === s.messages.length - 1
      return {
        id: messageId++,
        threadId: id,
        from: mine ? owner : s.from,
        replyTo: [],
        to: s.to ?? (mine ? [s.from] : [owner]),
        cc: [],
        date: last - (s.messages.length - 1 - i) * 5 * HOUR,
        subject: s.subject,
        text: mine ? raw.slice(2) : raw,
        hasHtml: final && !!s.html,
        unread: final && !!s.unread,
        attachments: final
          ? (s.files ?? []).map((f) => ({ id: attachmentId++, inline: false, ...f }))
          : [],
        canUnsubscribe: !!s.newsletter,
      }
    })
    // As in the store: everyone who wrote, or whom the owner wrote to when nobody else did.
    const writers = messages.map((m) => m.from)
    const people = writers.every((a) => a.email === owner.email)
      ? messages.flatMap((m) => m.to)
      : writers
    threads.set(id, {
      view: s.view ?? 'inbox',
      chosen: sorted?.reason.source === 'you',
      html: s.html ?? null,
      detail: {
        messages,
        summary: {
          id,
          accountId: account.id,
          subject: s.subject,
          participants: [...new Map(people.map((a) => [a.email, a])).values()],
          snippet: snippet(messages.at(-1)!.text),
          lastDate: last,
          messageCount: messages.length,
          unread: !!s.unread,
          favourite: !!s.favourite,
          hasAttachments: !!s.files?.length,
          categoryId: sorted?.categoryId ?? null,
          reason: sorted && clone(sorted.reason),
          snoozedUntil: null,
        },
      },
    })
  }
  if (!options.empty) SAMPLE_THREADS.forEach((s, index) => receive(index, me(s.account ?? 'work')))

  const { adding, stop } = createFirstRun(
    {
      accounts: () => accounts,
      add: (added) => void (accounts = [...accounts, added]),
      newId: () => `account-${newId()}`,
      receive,
      mailChanged: () => emit('mail-changed', null),
      report,
    },
    options.pace ?? 0,
  )

  /** What an agent leaves behind: a reply that waits for the person to read and send it. */
  const fromAgent = (): T.Draft[] =>
    [...threads.values()]
      .map((stored) => stored.detail.messages.at(-1)!)
      .filter((message) => message.subject === 'Thursday call, new time')
      .map((message) => ({
        id: 901,
        accountId: 'work',
        to: [message.from],
        cc: [],
        bcc: [],
        subject: `Re: ${message.subject}`,
        body: 'Hi Tomas,\n\n15:30 on Thursday works for me. The agenda is fine as it stands.\n\nSam Okafor\nOkafor Design',
        sourceMessageId: message.id,
        kind: 'reply',
        attachments: [],
        updatedAt: now - 5 * HOUR,
        writtenBy: 'Claude Code',
      }))
  let drafts: T.Draft[] = options.empty
    ? []
    : [
        {
          id: 900,
          accountId: 'work',
          to: [{ name: 'Amara Osei', email: 'amara@fernhouse.example' }],
          cc: [],
          bcc: [],
          subject: 'Phase two, a rough range',
          body: 'Hi Amara,\n\nGlad to hear it landed well. For twice the pages with the same team, I would expect',
          sourceMessageId: null,
          kind: 'new',
          attachments: [],
          updatedAt: now - 3 * HOUR,
        },
        ...fromAgent(),
      ]
  /** Stores a draft, under its own id when it has one. */
  const keep = (draft: T.Draft, writtenBy: string | null = null): T.Draft => {
    const { sourceMessageId } = draft
    // The message it answers may be gone by now.
    const source = [...threads.values()]
      .flatMap((s) => s.detail.messages)
      .find((m) => m.id === sourceMessageId)
    const saved: T.Draft = {
      ...clone(draft),
      id: draft.id || newId(),
      sourceMessageId: source?.id ?? null,
      updatedAt: Date.now(),
      writtenBy,
    }
    drafts = [saved, ...drafts.filter((d) => d.id !== saved.id)].sort(
      (a, b) => b.updatedAt - a.updatedAt || b.id - a.id,
    )
    return clone(saved)
  }
  let outbox: T.OutboxItem[] = []
  const timers = new Map<number, ReturnType<typeof setTimeout>>()
  /** Still within its undo time, so a restart has to wait for it. */
  const soon = (item: T.OutboxItem) => item.sendAt <= Date.now() + settings.undoSendSeconds * 1000
  const updates = createUpdates(options.update, options.pace ?? 0, {
    hasUnsent: () => outbox.some(soon),
    tell: (state) => emit('update-state', state),
  })
  const keys = new Map<T.AiProvider, string>()
  const aiSettings = new Map(
    FACTS.providers.map(
      ({ provider, fastModel, writingModel }): [T.AiProvider, T.AiProviderSettings] => [
        provider,
        { provider, fastModel, writingModel, conditionsConfirmed: false },
      ],
    ),
  )
  /** Requests that wait to be sent, with what the log says each is about. */
  const previews = new Map<string, { preview: T.AiPreview; accountId: string; subject: string }>()
  let log: { accountId: string; entry: T.AiLogEntry }[] = []

  /** Whatever relied on a provider ends when it can no longer be used. */
  const forget = (provider: T.AiProvider) => {
    if (settings.defaultAiProvider === provider) settings.defaultAiProvider = null
    for (const a of accounts)
      if (a.aiAutoSortProvider === provider)
        Object.assign(a, { aiAutoSort: false, aiAutoSortProvider: null })
  }

  const withdraw = (provider: T.AiProvider) => {
    aiSettings.get(provider)!.conditionsConfirmed = false
    forget(provider)
  }

  const inView = (s: Stored, view: T.View) => {
    const { summary } = s.detail
    const snoozed = summary.snoozedUntil !== null && summary.snoozedUntil > Date.now()
    if (view === 'favourites') return summary.favourite && s.view !== 'trash' && s.view !== 'junk'
    if (view === 'snoozed') return snoozed
    return s.view === view && !(view === 'inbox' && snoozed)
  }
  const matches = (s: Stored, search: string) => {
    const hay = [
      s.detail.summary.subject,
      ...s.detail.summary.participants.flatMap((a) => [a.name ?? '', a.email]),
      ...s.detail.messages.map((m) => m.text),
    ]
      .join(' ')
      .toLowerCase()
    return search
      .toLowerCase()
      .split(/\s+/)
      .filter(Boolean)
      .every((word) => {
        if (word === 'is:unread') return s.detail.summary.unread
        if (word === 'is:favourite') return s.detail.summary.favourite
        if (word === 'has:attachment') return s.detail.summary.hasAttachments
        if (word.startsWith('from:'))
          return s.detail.messages.some((m) =>
            `${m.from.name} ${m.from.email}`.toLowerCase().includes(word.slice(5)),
          )
        return hay.includes(word)
      })
  }
  const inList = (list: T.ThreadList) => (s: Stored) => {
    const { summary } = s.detail
    // A search from the inbox covers all mail but Trash and Junk. Any other stays in its list.
    const everywhere = !!list.search && list.view === 'inbox'
    return (
      (everywhere ? !inBin(s) : inView(s, list.view)) &&
      (!list.search || matches(s, list.search)) &&
      (!list.accountId || summary.accountId === list.accountId) &&
      (!list.categoryId || summary.categoryId === list.categoryId) &&
      (!list.unreadOnly || summary.unread)
    )
  }
  const get = (id: number) => threads.get(id) ?? gone('conversation')

  const inBin = (s: Stored) => s.view === 'trash' || s.view === 'junk'
  /** The newest message that someone else wrote, or the owner to themselves. */
  const received = ({ detail: { summary, messages } }: Stored) => {
    const { email } = me(summary.accountId)
    return messages.findLast((m) => m.from.email !== email || m.to.some((a) => a.email === email))
  }
  /** What would change something, by the rules of `moves.rs` in the store. */
  const can = (s: Stored): T.ThreadCan => ({
    archive: s.view === 'inbox' || inBin(s),
    moveToInbox:
      s.detail.summary.snoozedUntil !== null || inBin(s) || (s.view === 'archive' && !!received(s)),
    junk: s.view !== 'junk' && !!received(s),
    snooze: s.view === 'inbox',
  })
  const summaryOf = (s: Stored): T.ThreadSummary => clone({ ...s.detail.summary, can: can(s) })

  /** Returns whether it changed anything. */
  const act = (s: Stored, action: T.ThreadAction): boolean => {
    const { summary, messages } = s.detail
    const read = (unread: boolean) => {
      const newest = received(s)
      if (summary.unread === unread || (unread && !newest)) return false
      summary.unread = unread
      messages.forEach((m) => (m.unread = unread && m === newest))
      return true
    }
    const favourite = (on: boolean) => {
      if (summary.favourite === on) return false
      summary.favourite = on
      return true
    }
    const snooze = (until: number | null) => {
      if (summary.snoozedUntil === until) return false
      summary.snoozedUntil = until
      return true
    }
    /** What is filed or brought back is no longer waiting. */
    const move = (to: T.View) => {
      s.view = to
      summary.snoozedUntil = null
      return true
    }
    switch (action.type) {
      case 'markRead':
        return read(false)
      case 'markUnread':
        return read(true)
      case 'favourite':
        return favourite(true)
      case 'unfavourite':
        return favourite(false)
      // What the owner wrote goes back from Trash to Sent.
      case 'archive':
        return can(s).archive && move(inBin(s) && !received(s) ? 'sent' : 'archive')
      case 'moveToInbox':
        return can(s).moveToInbox && move(inBin(s) && !received(s) ? 'sent' : 'inbox')
      case 'delete':
        return s.view !== 'trash' && move('trash')
      case 'junk':
        return can(s).junk && move('junk')
      case 'snooze':
        return can(s).snooze && snooze(action.until)
      case 'unsnooze':
        return snooze(null)
      case 'deleteForever':
        return threads.delete(summary.id)
      case 'categorize': {
        const { categoryId } = action
        const reason = { source: 'you', text: 'you chose it', ruleId: null } as const
        sorting.file(s, categoryId ? { categoryId, reason } : null, true)
        return true
      }
    }
  }

  const agents = createAgents(
    {
      now,
      pace: options.pace ?? 0,
      accounts: () => accounts,
      categories: sorting.categories,
      file: sorting.file,
      threads,
      act,
      tell: emit,
    },
    options.agent,
  )

  const providerState = (provider: T.AiProvider): T.AiProviderState => {
    const key = keys.get(provider)
    const current = aiSettings.get(provider)!
    const { name, conditions, conditionsUrl, retention, enforced, limits, policyUrl, keysUrl } =
      PROVIDERS[provider]
    const blocked =
      key && !current.conditionsConfirmed ? `Confirm ${name}'s conditions for this key.` : null
    return {
      ...clone({
        name,
        conditions,
        conditionsUrl,
        retention,
        enforced,
        limits,
        policyUrl,
        keysUrl,
      }),
      settings: clone(current),
      hasKey: !!key,
      ready: !!key && !blocked,
      blockedReason: blocked,
    }
  }

  /** Chooses the provider and the model for a request, and keeps it until it is sent. */
  function prepared(
    ask: { provider: T.AiProvider | null },
    task: T.AiTask,
    about: { accountId: string; subject: string },
    build: (common: {
      facts: (typeof PROVIDERS)[T.AiProvider]
      model: string
      redact: boolean
      now: number
    }) => ReturnType<typeof buildRequest>,
  ): T.AiPreview {
    const states = (Object.keys(PROVIDERS) as T.AiProvider[]).map(providerState)
    const ready = (id: T.AiProvider | null) =>
      states.find((s) => s.ready && s.settings.provider === id)
    const chosen = ask.provider
      ? ready(ask.provider)
      : (ready(settings.defaultAiProvider) ?? states.find((s) => s.ready))
    if (!chosen) {
      const asked = states.filter((s) => !ask.provider || s.settings.provider === ask.provider)
      const reason = asked.find((s) => s.blockedReason)?.blockedReason
      return fail('ai_not_ready', reason ?? 'Add an AI provider in Settings first.')
    }
    const { provider } = chosen.settings
    const facts = PROVIDERS[provider]
    const { fastModel, writingModel } = aiSettings.get(provider)!
    const model = isWriting(task)
      ? writingModel.trim() || facts.writingModel
      : fastModel.trim() || facts.fastModel
    const preview: T.AiPreview = {
      ...build({ facts, model, redact: settings.redactBeforeAi, now }),
      token: `ai-${newId()}`,
      task,
      provider,
      providerName: facts.name,
      host: facts.host,
      model,
      retention: facts.retention,
      expiresAt: Date.now() + 600_000,
    }
    previews.set(preview.token, { preview, accountId: about.accountId, subject: about.subject })
    return clone(preview)
  }

  return {
    sample: true,
    accounts: async () => clone(accounts),
    presets: async () => clone(PRESETS),
    accountPresetFor: async (email, provider) => clone(presetFor(email, provider)),
    ...(options.empty ? adding : REFUSES_ACCOUNTS),
    updateAccount: async (id, patch) => {
      if (patch.aiAutoSort && !patch.aiAutoSortProvider)
        fail('ai_provider_missing', 'Choose the AI provider that new mail should go to first.')
      const agreed = patch.aiAutoSort === false ? { aiAutoSortProvider: null } : {}
      accounts = accounts.map((a) => (a.id === id ? { ...a, ...patch, ...agreed } : a))
      return clone(me(id))
    },
    removeAccount: async (id) => {
      stop(id)
      syncs.delete(id)
      accounts = accounts.filter((a) => a.id !== id)
      log = log.filter((l) => l.accountId !== id)
      for (const [token, p] of previews) if (p.accountId === id) previews.delete(token)
      agents.accountRemoved(id)
      for (const [key, s] of threads) if (s.detail.summary.accountId === id) threads.delete(key)
      drafts = drafts.filter((d) => d.accountId !== id)
      for (const o of outbox) if (o.draft.accountId === id) clearTimeout(timers.get(o.id))
      outbox = outbox.filter((o) => o.draft.accountId !== id)
      // To a restart that waits, a message that is gone from the outbox has left.
      updates.messageLeft()
      emit('mail-changed', null)
      emit('outbox-changed', null)
    },
    syncNow: async () => {
      // An account that is still being read says so itself when it is done.
      for (const { accountId, phase } of [...syncs.values()])
        if (phase === 'idle') report(accountId, 'idle')
    },
    syncStates: async () => clone([...syncs.values()]),

    counts: async (accountId) => {
      const all = [...threads.values()].filter(
        (s) => !accountId || s.detail.summary.accountId === accountId,
      )
      const unread = all.filter((s) => inView(s, 'inbox') && s.detail.summary.unread)
      const byCategory: Record<string, number> = {}
      for (const s of unread) {
        const c = s.detail.summary.categoryId
        if (c) byCategory[c] = (byCategory[c] ?? 0) + 1
      }
      return {
        inboxUnread: unread.length,
        favourites: all.filter((s) => inView(s, 'favourites')).length,
        snoozed: all.filter((s) => inView(s, 'snoozed')).length,
        drafts: drafts.filter((d) => !accountId || d.accountId === accountId).length,
        categories: byCategory,
      }
    },
    threads: async (q) => {
      const [date, id] = q.cursor?.split(':').map(Number) ?? [Infinity, 0]
      const items = [...threads.values()]
        .filter(inList(q))
        .map(summaryOf)
        .sort((a, b) => b.lastDate - a.lastDate || b.id - a.id)
        // What was above the end of the last page may be gone, so it is not counted.
        .filter((t) => t.lastDate < date! || (t.lastDate === date && t.id < id!))
      const page = items.slice(0, q.limit)
      const last = page.at(-1)
      return {
        items: page,
        nextCursor: last && page.length < items.length ? `${last.lastDate}:${last.id}` : null,
      }
    },
    listed: async (list, ids) => {
      const there = inList(list)
      return ids.filter((id) => threads.has(id) && there(threads.get(id)!))
    },
    thread: async (id) => {
      const s = get(id)
      return { summary: summaryOf(s), messages: clone(s.detail.messages) }
    },
    messageFrame: async (id) => {
      const s = [...threads.values()].find((t) => t.detail.messages.some((m) => m.id === id))
      return { url: null, html: s?.html ?? null, blockedRemote: 0 }
    },
    saveAttachment: async () => fail('sample', 'Sample attachments have no file behind them.'),
    // The commands for changes send no event. Who asked for one loads again what it shows.
    apply: async (ids, action) => {
      const asked = [...new Set(ids)].sort((a, b) => a - b)
      const found = asked.flatMap((id) => threads.get(id) ?? [])
      if (asked.length && !found.length) gone('conversation')
      if (action.type === 'deleteForever' && !found.every(inBin))
        fail(
          'not_in_trash',
          'Mail can only be deleted for good from Trash or Junk. Nothing was deleted. Move it to Trash first.',
        )
      if (action.type === 'snooze' && action.until <= Date.now())
        fail('invalid_snooze', 'That time has already passed. Choose a later time.')
      if (action.type === 'snooze' && found.length && !found.some((s) => can(s).snooze))
        fail('not_in_inbox', 'Only mail in the inbox can be snoozed. Move it to the inbox first.')
      if (action.type === 'categorize' && action.categoryId)
        if (!sorting.categories().some((c) => c.id === action.categoryId)) gone('category')
      const property = PROPERTY[action.type]
      const before = new Map<number, string>()
      for (const s of found) {
        const was = property ? kept(s, property) : ''
        if (act(s, action)) before.set(s.detail.summary.id, was)
      }
      const changed = [...before.keys()]
      if (!changed.length || !property) return { undoToken: null, changed }
      const learns = action.type === 'categorize' && action.learn
      const learned = learns ? found.map((s) => sorting.learn(s, action.categoryId)) : []
      const rules = learned.filter((rule) => rule !== null)
      return { undoToken: undos.note(property, before, rules), changed }
    },
    undo: async (token) => undos.undo(token),
    unsubscribe: async () => fail('sample', 'Sample newsletters have no unsubscribe address.'),

    ...sorting.calls,

    reply: async (message, kind, body) =>
      clone(reply(me(get(message.threadId).detail.summary.accountId), message, kind, body)),
    drafts: async () => clone(drafts),
    saveDraft: async (draft) => {
      me(draft.accountId)
      const before = drafts.find((d) => d.id === draft.id)
      if (draft.id && !before)
        fail('not_found', 'That draft has already been sent or deleted, so it was not saved again.')
      return keep(draft, before?.writtenBy)
    },
    // No agent is connected to the sample mailbox, so nothing changes a draft behind the list.
    openDraft: async (id) => clone(drafts.find((d) => d.id === id) ?? gone('draft')),
    deleteDraft: async (id) => {
      drafts = drafts.filter((d) => d.id !== id)
    },
    send: async (draft, sendAt) => {
      const everyone = [...draft.to, ...draft.cc, ...draft.bcc]
      if (!everyone.length) fail('no_recipients', 'Add at least one recipient before sending.')
      if (!everyone.every(({ email }) => /^[^@]+@./.test(email.trim())))
        fail(
          'invalid_recipient',
          'One of the addresses is not complete. Correct it and send again.',
        )
      me(draft.accountId)
      const before = drafts.find((d) => d.id === draft.id)
      if (draft.id && !before)
        fail(
          'not_found',
          'That draft has already been sent or deleted. Check the outbox and Sent before sending again.',
        )
      drafts = drafts.filter((d) => d.id !== draft.id)
      const at = sendAt ?? Date.now() + settings.undoSendSeconds * 1000
      const item: T.OutboxItem = {
        id: newId(),
        draft: { ...clone(draft), writtenBy: before?.writtenBy ?? null },
        sendAt: at,
        status: 'waiting',
        error: null,
      }
      outbox = [...outbox, item].sort((a, b) => a.sendAt - b.sendAt || a.id - b.id)
      timers.set(
        item.id,
        setTimeout(
          () => {
            outbox = outbox.filter((o) => o.id !== item.id)
            updates.messageLeft()
            emit('outbox-changed', null)
          },
          Math.min(at - Date.now(), 2 ** 31 - 1),
        ),
      )
      emit('outbox-changed', null)
      return clone(item)
    },
    outbox: async () => clone(outbox),
    cancelSend: async (id) => {
      const item = outbox.find((o) => o.id === id) ?? gone('outgoing message')
      clearTimeout(timers.get(id))
      outbox = outbox.filter((o) => o.id !== id)
      const draft = keep(item.draft, item.draft.writtenBy)
      if (soon(item)) updates.endWait()
      emit('outbox-changed', null)
      return draft
    },
    pickAttachments: async () => [],
    contacts: async (prefix) => {
      const seen = new Map<string, T.Address>()
      for (const { detail } of threads.values())
        for (const a of detail.summary.participants)
          if (a.email !== me(detail.summary.accountId).email) seen.set(a.email, a)
      const q = prefix.toLowerCase()
      return [...seen.values()]
        .filter((a) => `${a.name} ${a.email}`.toLowerCase().includes(q))
        .slice(0, 6)
    },

    aiProviders: async () => (Object.keys(PROVIDERS) as T.AiProvider[]).map(providerState),
    setAiKey: async (provider, key) => {
      // The conditions were confirmed for the old key only.
      if (keys.get(provider) !== key) withdraw(provider)
      keys.set(provider, key)
      return {
        ok: true,
        message:
          'Saved in the sample mailbox only. It has not been checked, and a reload forgets it.',
      }
    },
    clearAiKey: async (provider) => {
      keys.delete(provider)
      withdraw(provider)
    },
    saveAiSettings: async (next) => {
      aiSettings.set(next.provider, clone(next))
      if (!next.conditionsConfirmed) forget(next.provider)
    },
    aiModels: async (provider) => [PROVIDERS[provider].fastModel, PROVIDERS[provider].writingModel],
    prepareAi: async (ask) => {
      const { detail } = get(ask.threadId)
      return prepared(ask, ask.task, detail.summary, (common) =>
        buildRequest({
          ...common,
          task: ask.task,
          instruction: ask.instruction ?? null,
          messages: detail.messages,
          categories: sorting.categories(),
        }),
      )
    },
    prepareAiMessage: async (ask) => {
      const account = me(ask.accountId)
      return prepared(ask, 'draftMessage', { accountId: account.id, subject: ask.subject }, (c) => {
        if (!ask.instruction.trim())
          fail('ai_no_instruction', 'Say what the message should be about, then try again.')
        return buildMessageRequest({ ...c, ...ask, signed: !!account.signature.trim() })
      })
    },
    runAi: async (token) => {
      const waiting =
        previews.get(token) ?? fail('ai_expired', 'This request has expired. Prepare it again.')
      previews.delete(token)
      const { preview, accountId, subject } = waiting
      const entry: T.AiLogEntry = {
        id: newId(),
        at: Date.now(),
        provider: preview.provider,
        model: preview.model,
        task: preview.task,
        threadSubject: subject,
        automatic: false,
        payload: preview.payload,
        inputTokens: preview.estimatedInputTokens,
        outputTokens: 60,
        ok: true,
        error: null,
      }
      log = [{ accountId, entry }, ...log]
      if (preview.task === 'categorize')
        return {
          type: 'category',
          categoryId: 'clients',
          reason: 'the sender is asking about paid project work',
        }
      if (preview.task === 'draftMessage')
        return {
          type: 'text',
          text: 'Hello,\n\nI would like to talk about this next week. Would [add a day] suit you? (Sample draft. Nothing was sent to an AI provider.)\n\nBest regards,',
        }
      return {
        type: 'text',
        text:
          preview.task === 'summarize'
            ? 'This is a sample answer. Nothing was sent.\n\n- Two edits remain before signing.\n- Clause 7.2 should say fourteen days, not thirty.\n- Clause 7.4 names the old address.'
            : 'Hi,\n\nThanks, that all looks right to me. Please go ahead. (Sample draft. Nothing was sent to an AI provider.)\n\nBest,\nSam',
      }
    },
    aiLog: async (before) =>
      clone(
        log
          .map((l) => l.entry)
          .filter((e) => before === null || e.id < before)
          .slice(0, AI_LOG_PAGE),
      ),
    clearAiLog: async () => {
      log = []
    },

    ...agents.calls,

    ...updates.calls,

    settings: async () => clone(settings),
    saveSettings: async (next) => {
      settings = clone(next)
    },
    openMail: async () => updates.mailOpened(),
    startOver: async () => {},
    dataInfo: async () => ({ path: 'In memory only', bytes: 0, version: '0.1.0' }),
    eraseAll: async () =>
      fail('sample', 'The sample mailbox keeps nothing, so there is nothing to erase.'),
    openExternal: async (url) => {
      window.open(url, '_blank', 'noopener,noreferrer')
    },
    on: async (event, handler) => {
      const set = handlers.get(event) ?? new Set()
      set.add(handler as never)
      handlers.set(event, set)
      return () => set.delete(handler as never)
    },
  }
}
