import { defineStore } from 'pinia'
import { computed, onScopeDispose, ref } from 'vue'
import { useBackend } from '@/lib/api'
import type { Address, Draft, DraftKind, Message, OutboxItem } from '@/lib/types'
import { useMail } from './mail'
import { useUi } from './ui'

const prefix = (subject: string, tag: 'Re' | 'Fwd') =>
  new RegExp(`^\\s*${tag === 'Re' ? 're' : 'fwd?'}\\s*:`, 'i').test(subject)
    ? subject
    : `${tag}: ${subject}`

const unique = (list: Address[], except: Set<string>) => {
  const seen = new Set(except)
  return list.filter((a) => {
    const key = a.email.toLowerCase()
    return seen.has(key) ? false : seen.add(key)
  })
}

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

  const signature = (accountId: string) => {
    const text = mail.accounts.find((a) => a.id === accountId)?.signature.trim()
    return text ? `\n\n${text}` : ''
  }

  /** AI drafts sign off with the person's name. The signature replaces that, not repeats it. */
  const withSignature = (body: string, accountId: string) => {
    const sign = signature(accountId)
    if (!sign || !body) return body + sign
    const lines = body.trimEnd().split('\n')
    const last = lines.at(-1)!.trim().toLowerCase()
    const name = sign.trim().split('\n')[0]!.trim().toLowerCase()
    if (last && (last === name || last === name.split(/\s+/)[0])) lines.pop()
    return lines.join('\n').trimEnd() + sign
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

  const isMe = (address: Address) => {
    const mine = mail.accounts.find((a) => a.id === mail.detail?.summary.accountId)
    return mine?.email.toLowerCase() === address.email.toLowerCase()
  }
  const isMine = (message: Message) => isMe(message.from)

  /**
   * Who a reply goes to. Answering your own message writes to the same people
   * again. A form on your website also writes from your address, but only to
   * you, and names the visitor as the one to answer.
   */
  const replyTo = (message: Message) => {
    const form = message.to.every(isMe) && message.replyTo.some((a) => !isMe(a))
    if (isMine(message) && !form) return message.to
    return message.replyTo.length ? message.replyTo : [message.from]
  }

  /** False when the message being written could not make room for it. */
  async function respond(kind: Exclude<DraftKind, 'new'>, message?: Message, body = '') {
    const source = message ?? mail.detail?.messages.at(-1)
    const accountId = mail.detail?.summary.accountId
    if (!source || !accountId) return false
    const mine = new Set([mail.accounts.find((a) => a.id === accountId)?.email.toLowerCase() ?? ''])
    const own = isMine(source)
    const to = kind === 'forward' ? [] : replyTo(source)
    const taken = new Set([...mine, ...to.map((a) => a.email.toLowerCase())])
    return start({
      ...blank(accountId),
      kind,
      to: unique(to, new Set()),
      cc: kind === 'replyAll' ? unique([...(own ? [] : source.to), ...source.cc], taken) : [],
      subject: prefix(source.subject, kind === 'forward' ? 'Fwd' : 'Re'),
      body: withSignature(body, accountId),
      sourceMessageId: source.id,
    })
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
   * False when this one failed.
   */
  function save(): Promise<boolean> {
    clearTimeout(timer)
    const current = draft.value
    if (!current || isEmpty(current)) return Promise.resolve(true)
    saved.value = 'saving'
    const job = chain.then(async () => {
      try {
        const result = await useBackend().saveDraft({ ...current, id: current.id })
        current.id = result.id
        // So that the list never opens an older copy than the one just saved.
        drafts.value = drafts.value.map((d) => (d.id === result.id ? result : d))
        saved.value = 'saved'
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

  /** Offered again when the message now open cannot make room for it. */
  function offerBack(discarded: Draft) {
    const run = async () => {
      if (!(await start({ ...discarded, id: 0 }))) offerBack(discarded)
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
   * message. Says why Sortwren must not restart, or null when nothing would be lost.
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
    create,
    write,
    replyTo,
    respond,
    answer,
    start,
    touch,
    save,
    close,
    discard,
    send,
    settle,
    cancel,
    load,
  }
})
