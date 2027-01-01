import { defineStore } from 'pinia'
import { computed, onScopeDispose, ref, watch } from 'vue'
import { useBackend } from '@/lib/api'
import type { Address, Draft, DraftKind, Message, OutboxItem } from '@/lib/types'
import { useMail } from './mail'
import { useUi } from './ui'

/** A subject that already starts with "Fwd:" or "Fw:" stays as it is. */
const forwarding = (subject: string) =>
  /^\s*fwd?\s*:/i.test(subject) ? subject : `Fwd: ${subject}`

export const useCompose = defineStore('compose', () => {
  const ui = useUi()
  const mail = useMail()
  const draft = ref<Draft | null>(null)
  const drafts = ref<Draft[]>([])
  const outbox = ref<OutboxItem[]>([])
  const saved = ref<'idle' | 'saving' | 'saved' | 'failed'>('idle')
  const sending = ref(false)
  /** Recipients that are not addresses yet. They move with the message, and are not saved. */
  const typed = ref({ to: '', cc: '', bcc: '' })
  /** Set when a new message is opened, which then takes the focus. */
  const fresh = ref(false)
  /** Set when a message is called back or moves, so that typing can carry on in it. */
  const recalled = ref(false)
  let timer: ReturnType<typeof setTimeout> | undefined
  onScopeDispose(() => clearTimeout(timer))
  let chain: Promise<unknown> = Promise.resolve()
  /** The last Send. True once the message is in the outbox. */
  let queued: Promise<boolean> = Promise.resolve(true)
  /** The message that closed because its account was removed. What waited for that lets it go. */
  let dropped: Draft | null = null

  const scheduled = computed(() => outbox.value.filter((o) => o.status !== 'sending'))
  const failed = computed(() => outbox.value.filter((o) => o.status === 'failed'))

  /** A reply sits under the conversation it answers, so that stays readable. */
  const docked = computed(
    () =>
      draft.value !== null &&
      draft.value.sourceMessageId !== null &&
      ui.screen === 'mail' &&
      mail.listPlace &&
      !!mail.detail?.messages.some((m) => m.id === draft.value?.sourceMessageId),
  )

  const blank = (accountId: string): Draft => ({
    id: 0,
    accountId,
    to: [],
    cc: [],
    bcc: [],
    subject: '',
    body: '',
    sourceMessageId: null,
    kind: 'new',
    attachments: [],
    updatedAt: Date.now(),
  })

  /** Under a new message and a forward. A reply gets its signature with its other fields. */
  const signature = (accountId: string) => {
    const text = mail.accounts.find((a) => a.id === accountId)?.signature.trim()
    return text ? `\n\n${text}` : ''
  }

  /**
   * Opens a message in the composer. False when the one already there could not
   * be saved: it stays, because nothing else has its text.
   */
  async function start(next: Draft): Promise<boolean> {
    // The composer is ahead of the copy that a list holds.
    if (next.id && next.id === draft.value?.id) return true
    if (draft.value && !(await close())) return false
    draft.value = next
    fresh.value = !next.id
    typed.value = { to: '', cc: '', bcc: '' }
    saved.value = 'idle'
    return true
  }

  /**
   * Opens a draft from the list. One that an agent wrote is asked for again, because the agent
   * may have changed it since the list was read. From then on it is the person's, and the agent
   * can no longer change it. False when it is not in the composer afterwards.
   */
  async function open(listed: Draft): Promise<boolean> {
    if (!listed.writtenBy || listed.id === draft.value?.id) return start({ ...listed })
    // First, so that a draft is not taken from its agent and then not shown.
    if (draft.value && !(await close())) return false
    try {
      return await start(await useBackend().openDraft(listed.id))
    } catch (error) {
      ui.reportError(error)
      await load()
      return false
    }
  }

  async function create() {
    const accountId = mail.accountId ?? mail.accounts[0]?.id
    if (!accountId) return ui.openSettings('accounts')
    await start({ ...blank(accountId), body: signature(accountId) })
  }

  /** A message with its content given, such as from a clicked email address. */
  async function write(to: Address[], subject: string, body: string, from?: string) {
    const accountId = from ?? mail.accountId ?? mail.accounts[0]?.id
    return !!accountId && start({ ...blank(accountId), to, subject, body })
  }

  /** Set while Rust works out a reply. The keys wait for it, so that they act on what follows. */
  const pending = ref(false)
  /** Counts what was asked for, so that only the last answer opens a message. */
  let asked = 0
  // Leaving the conversation gives the reply up, also when the answer never comes.
  watch(
    () => mail.openId,
    () => {
      asked++
      pending.value = false
    },
    { flush: 'sync' },
  )

  /**
   * Answers or forwards a message, the last of the open conversation unless one is given. Who a
   * reply goes to, its Cc, its subject and its signature come from Rust, which has the one rule
   * for them. `body` is the text of a reply so far. False when the reply could not be worked out,
   * when the message being written could not make room for it, or when something else was asked
   * for before Rust answered: another reply, another conversation or another message to write.
   */
  async function respond(kind: Exclude<DraftKind, 'new'>, message?: Message, body = '') {
    const source = message ?? mail.detail?.messages.at(-1)
    const accountId = mail.detail?.summary.accountId
    if (!source || !accountId) return false
    const mine = ++asked
    const from = mail.detail?.summary.id
    const before = draft.value
    const next = { ...blank(accountId), kind, sourceMessageId: source.id }
    if (kind === 'forward') {
      pending.value = false
      return start({ ...next, subject: forwarding(source.subject), body: signature(accountId) })
    }
    pending.value = true
    try {
      const reply = await useBackend().reply(source, kind, body)
      if (mine !== asked || mail.detail?.summary.id !== from || draft.value !== before) return false
      return await start({ ...next, ...reply })
    } catch (error) {
      if (mine === asked) ui.reportError(error)
      return false
    } finally {
      if (mine === asked) pending.value = false
    }
  }

  /** Opens a conversation and answers it, unless another one was opened meanwhile. */
  async function answer(id: number, kind: Exclude<DraftKind, 'new'>) {
    await mail.open(id)
    return mail.detail?.summary.id === id && respond(kind)
  }

  const isEmpty = (d: Draft) =>
    !d.to.length &&
    !d.cc.length &&
    !d.bcc.length &&
    !d.subject.trim() &&
    !d.attachments.length &&
    (!d.body.trim() || d.body.trim() === signature(d.accountId).trim())

  /**
   * Saves run one after another so a slow first save cannot create two drafts.
   * False when this one failed. A message that went with its account has nothing to save.
   */
  function save(): Promise<boolean> {
    clearTimeout(timer)
    const current = draft.value
    if (!current || isEmpty(current)) return Promise.resolve(true)
    saved.value = 'saving'
    const job = chain.then(async () => {
      if (current === dropped) return true
      try {
        const isNew = !current.id
        const result = await useBackend().saveDraft({ ...current, id: current.id })
        current.id = result.id
        // So that the list never opens an older copy than the one just saved.
        drafts.value = drafts.value.map((d) => (d.id === result.id ? result : d))
        saved.value = 'saved'
        // Nothing else says that there is one more, for the list and the count in the sidebar.
        if (isNew) await load()
        return true
      } catch (error) {
        saved.value = 'failed'
        ui.reportError(error)
        return false
      }
    })
    chain = job
    return job
  }

  function touch() {
    saved.value = 'idle'
    clearTimeout(timer)
    timer = setTimeout(() => void save(), 900)
  }

  /** False when the message could not be saved, and so stays open. */
  async function close(): Promise<boolean> {
    if (!(await save())) return false
    draft.value = null
    await load()
    return true
  }

  /**
   * Runs the removal of an account between two saves, so that none is refused because of it.
   * Afterwards the open message is closed if it would be sent from that account, without saving
   * and without Undo: the person agreed to erase it. If the removal fails, it stays.
   */
  function removing(accountId: string, removal: () => Promise<void>): Promise<void> {
    const job = Promise.all([chain, queued]).then(async () => {
      const before = drafts.value
      await removal()
      const current = draft.value
      if (current?.accountId === accountId) {
        clearTimeout(timer)
        dropped = current
        draft.value = null
      } else if (current && before.some((d) => d.id === current.id && d.accountId === accountId))
        // Another sender was chosen since the last save, so only the stored copy is gone.
        current.id = 0
    })
    chain = job.catch(() => {})
    return job
  }

  /** Offered again when the message now open cannot make room for it. */
  function offerBack(discarded: Draft) {
    const run = async () => {
      // What comes back is a new draft, and the person's own.
      if (!(await start({ ...discarded, id: 0, writtenBy: null }))) offerBack(discarded)
    }
    ui.offerUndo(run)
    ui.toast('Draft discarded', { action: { label: 'Undo', run, undoes: true } })
  }

  async function discard() {
    clearTimeout(timer)
    const current = draft.value
    draft.value = null
    await chain
    if (!current?.id) return
    try {
      await useBackend().deleteDraft(current.id)
      await load()
      offerBack(current)
    } catch (error) {
      ui.reportError(error)
    }
  }

  function send(sendAt: number | null = null) {
    const current = draft.value
    if (current && !sending.value) queued = queue(current, sendAt)
    return queued
  }

  async function queue(current: Draft, sendAt: number | null) {
    sending.value = true
    try {
      await save()
      if (current === dropped) return false
      const item = await useBackend().send(current, sendAt)
      draft.value = null
      const wait = Math.max(0, item.sendAt - Date.now())
      // It is only queued here. If it cannot go out, the outbox says so.
      const run = wait > 0 ? () => cancel(item.id) : null
      // Z reaches it for as long as the message has not left.
      if (run) ui.offerUndo(run, wait)
      else ui.lastUndo = null
      ui.toast(sendAt ? 'Message scheduled' : 'Sending', {
        ms: sendAt ? 8000 : Math.max(wait, 3000),
        deadline: !sendAt,
        action: run ? { label: 'Undo', run, undoes: true } : undefined,
      })
      await load()
      return true
    } catch (error) {
      ui.reportError(error)
      return false
    } finally {
      sending.value = false
    }
  }

  /**
   * Before a restart, once nothing takes input any more: waits for a Send and saves the open
   * message. Says why Deskpost must not restart, or null when nothing would be lost.
   */
  async function settle(): Promise<string | null> {
    if (sending.value && !(await queued)) return 'your message could not be sent'
    if (!draft.value) return null
    const { to, cc, bcc } = typed.value
    const fields = { To: to.trim(), Cc: cc.trim(), Bcc: bcc.trim() }
    for (const [field, rest] of Object.entries(fields))
      if (rest) return `"${rest}" in ${field} is not an email address yet`
    return (await save()) ? null : 'your draft could not be saved'
  }

  async function cancel(id: number) {
    try {
      const opened = await start(await useBackend().cancelSend(id))
      recalled.value = opened
      await load()
      if (!opened) ui.toast('The message you called back is in Drafts')
    } catch (error) {
      ui.reportError(error)
    }
  }

  async function load() {
    try {
      const api = useBackend()
      ;[drafts.value, outbox.value] = await Promise.all([api.drafts(), api.outbox()])
      await mail.loadCounts()
    } catch (error) {
      ui.reportError(error)
    }
  }

  return {
    draft,
    docked,
    drafts,
    outbox,
    scheduled,
    failed,
    saved,
    sending,
    typed,
    fresh,
    recalled,
    pending,
    create,
    write,
    open,
    respond,
    answer,
    start,
    touch,
    save,
    close,
    discard,
    removing,
    send,
    settle,
    cancel,
    load,
  }
})
