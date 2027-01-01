import { DOMWrapper } from '@vue/test-utils'
import { describe, expect, it, onTestFinished, vi } from 'vitest'
import type { Backend } from '@/lib/api'
import { personName } from '@/lib/format'
import { createSampleBackend } from '@/lib/sample/backend'
import type { AccountInput, Draft, ThreadSummary } from '@/lib/types'
import { useCompose } from '@/stores/compose'
import { useMail } from '@/stores/mail'
import { useSettings } from '@/stores/settings'
import { useUi } from '@/stores/ui'
import {
  body,
  click,
  control,
  dialog,
  elsewhere,
  fill,
  held,
  leave,
  press,
  region,
  settle,
  start,
  text,
} from './helpers'

const offline = { code: 'offline', message: 'You are offline.', retryable: true }

describe('reading', () => {
  it('opens a conversation, says why it was sorted and marks it read', async () => {
    await start()
    const mail = useMail()
    const unread = mail.counts.inboxUnread
    await press('j')
    expect(region('Reading pane').textContent).toContain('Contract redline, clause 7')
    expect(text()).toContain('because you have written to this sender 14 times')
    expect(mail.counts.inboxUnread).toBe(unread - 1)
  })
  it('shows email HTML only inside a sandbox without scripts or same-origin access', async () => {
    await start()
    const mail = useMail()
    let frame: Element | null = null
    for (let i = 0; i < mail.threads.length && !frame; i++) {
      await press('j')
      frame = document.querySelector('iframe')
    }
    expect(frame).not.toBeNull()
    expect(frame!.getAttribute('sandbox')).toBe('allow-popups')
    expect(frame!.getAttribute('referrerpolicy')).toBe('no-referrer')
  })
  it('asks before loading remote images', async () => {
    const messageFrame = vi.fn(async (_id: number, remote: boolean) => ({
      url: null,
      html: '<p>Hi</p>',
      blockedRemote: remote ? 0 : 3,
    }))
    await start({ messageFrame })
    while (!document.querySelector('iframe')) await press('j')
    expect(messageFrame.mock.calls.every(([, remote]) => remote === false)).toBe(true)
    await click('Load images')
    expect(messageFrame.mock.lastCall![1]).toBe(true)
    expect(text()).not.toContain('Images are blocked')
  })
  it('loads a formatted message once it is near the visible part', async () => {
    onTestFinished(() => void vi.unstubAllGlobals())
    const seen: { show: () => void; root?: Element | Document | null }[] = []
    vi.stubGlobal(
      'IntersectionObserver',
      class {
        constructor(show: (entries: object[]) => void, options: IntersectionObserverInit) {
          seen.push({ show: () => show([{ isIntersecting: true }]), root: options.root })
          show([{ isIntersecting: false }])
        }
        observe() {}
        disconnect() {}
      },
    )
    const messageFrame = vi.fn(async () => ({ url: null, html: '<p>Hi</p>', blockedRemote: 0 }))
    await start({ messageFrame })
    const mail = useMail()
    while (!mail.detail?.messages.at(-1)?.hasHtml) await press('j')
    expect(messageFrame).not.toHaveBeenCalled()
    const last = seen.at(-1)!
    expect((last.root as Element).className).toContain('overflow-y-auto')
    last.show()
    await settle()
    expect(messageFrame).toHaveBeenCalledOnce()
    expect(document.querySelector('iframe')).not.toBeNull()
  })
  it('previews only the start of a long message that is closed', async () => {
    const { api } = await start()
    const thread = api.thread
    api.thread = async (id) => {
      const detail = await thread(id)
      for (const m of detail.messages) m.text = `\n\nStart ${'word '.repeat(10_000)}`
      return detail
    }
    const mail = useMail()
    while ((mail.detail?.messages.length ?? 0) < 2) await press('j')
    const closed = document.querySelector('article p.truncate')!
    expect(closed.textContent).toMatch(/^Start word/)
    expect(closed.textContent!.length).toBeLessThan(1000)
  })
  it('opens and closes a message with its whole header', async () => {
    await start()
    const mail = useMail()
    while ((mail.detail?.messages.length ?? 0) < 2) await press('j')
    const card = document.querySelector('article')!
    const header = card.querySelector('header')!
    const toggle = control(new RegExp(`^${personName(mail.detail!.messages[0]!.from)}, `), header)
    // It fills the header, so that the preview and the space around it open the message too.
    expect(toggle.classes()).toEqual(expect.arrayContaining(['absolute', 'inset-0']))
    expect(header.classList).toContain('relative')
    expect(header.querySelector('.selectable')).toBeNull()
    expect(toggle.attributes('aria-expanded')).toBe('false')
    await toggle.trigger('click')
    expect(toggle.attributes('aria-expanded')).toBe('true')
    expect(header.querySelector('p')).toBeNull()

    // The time lies above it, for its tooltip.
    await new DOMWrapper(header.querySelector('time')!).trigger('click')
    expect(toggle.attributes('aria-expanded')).toBe('false')
    await toggle.trigger('click')

    // Turned, the chevron lies above it as well, and must let the click through.
    expect(header.querySelector('.rotate-180')!.classList).toContain('pointer-events-none')

    // What has a use of its own is above it, and does not close the message.
    const to = control(/^to /, header)
    await to.trigger('click')
    expect(to.attributes('aria-expanded')).toBe('true')
    expect(toggle.attributes('aria-expanded')).toBe('true')
    const reply = control('Reply to this message', header)
    const texts = [...header.querySelectorAll('.selectable')]
    expect(texts.map((el) => el.tagName)).toEqual(['SPAN', 'DL'])
    for (const el of [to.element, reply.element, header.querySelector('time')!, ...texts])
      expect(el.classList).toContain('relative')
    // The second click of a double click on a closed header can land on it.
    reply.element.dispatchEvent(new MouseEvent('click', { bubbles: true, detail: 2 }))
    await settle()
    expect(useCompose().draft).toBeNull()
    await reply.trigger('click')
    await settle()
    expect(useCompose().draft?.sourceMessageId).toBe(mail.detail!.messages[0]!.id)
  })
  it('says that a closed message has attachments', async () => {
    const { api } = await start()
    const thread = api.thread
    api.thread = async (id) => {
      const detail = await thread(id)
      for (const m of detail.messages) m.attachments = detail.messages.at(-1)!.attachments
      return detail
    }
    const mail = useMail()
    while ((mail.detail?.messages.length ?? 0) < 2) await press('j')
    const toggle = control(/, has attachments$/, document.querySelector('article')!)
    await toggle.trigger('click')
    expect(toggle.attributes('aria-label')).not.toContain('attachments')
  })
  it('keeps room for the address beside a long sender name', async () => {
    const { api } = await start()
    const thread = api.thread
    api.thread = async (id) => {
      const detail = await thread(id)
      detail.messages[0]!.from = { name: 'Your bank '.repeat(20), email: 'x@evil.example' }
      detail.messages[1]!.from = { name: null, email: 'nobody@long.example' }
      return detail
    }
    const mail = useMail()
    while ((mail.detail?.messages.length ?? 0) < 2) await press('j')
    const [named, unnamed] = [
      ...document.querySelectorAll('article header .font-semibold.truncate'),
    ]
    expect(named!.classList).toContain('max-w-2/3')
    expect(named!.nextElementSibling!.textContent).toBe('x@evil.example')
    expect(unnamed!.textContent).toBe('nobody@long.example')
    expect(unnamed!.classList).toContain('max-w-full')
  })
  it('does not offer to close the only message of a conversation', async () => {
    await start()
    const mail = useMail()
    while (mail.detail?.messages.length !== 1) await press('j')
    const header = document.querySelector('article header')!
    expect(header.querySelector('[data-toggle]')).toBeNull()
    expect(header.querySelector('.rotate-180')).toBeNull()
    await new DOMWrapper(header.querySelector('time')!).trigger('click')
    expect(control(/^to /, header).exists()).toBe(true)
  })
  it('falls back to plain text when the formatted message cannot be shown', async () => {
    await start({ messageFrame: () => Promise.reject(offline) })
    while (!text().includes('You are offline.')) await press('j')
    expect(document.querySelector('iframe')).toBeNull()
  })
  it('explains a conversation that cannot be opened and offers a retry', async () => {
    const { api } = await start()
    const thread = api.thread
    api.thread = () => Promise.reject(offline)
    await press('j')
    expect(region('Reading pane').textContent).toContain('You are offline.')
    api.thread = thread
    await click('Try again')
    expect(region('Reading pane').textContent).toContain('Contract redline')
  })
})

describe('acting on mail', () => {
  it('archives, moves to the next conversation and undoes', async () => {
    await start()
    const mail = useMail()
    await press('j')
    const first = mail.openId
    await press('e')
    expect(mail.threads.some((t) => t.id === first)).toBe(false)
    expect(mail.openId).not.toBe(first)
    await press('z')
    expect(mail.threads.some((t) => t.id === first)).toBe(true)
  })
  it.each([
    ['Delete', 'trash'],
    ['Mark as junk', 'junk'],
  ] as const)('%s moves the conversation to %s', async (name, place) => {
    await start()
    const mail = useMail()
    await press('j')
    const id = mail.openId
    await click(name, region('Conversation actions'))
    mail.go(place)
    await settle()
    expect(mail.threads.map((t) => t.id)).toContain(id)
  })
  it('deletes for good only after confirmation', async () => {
    const { api } = await start()
    const apply = vi.spyOn(api, 'apply')
    await press('j')
    await press('#')
    useMail().go('trash')
    await settle()
    await press('j')
    await click('Delete for good', region('Conversation actions'))
    expect(text()).toContain('This cannot be undone.')
    expect(apply.mock.calls.some(([, a]) => a.type === 'deleteForever')).toBe(false)
    await click('Delete for good', document.querySelector('dialog')!)
    expect(apply.mock.lastCall![1].type).toBe('deleteForever')
  })
  it('favourites, marks unread, snoozes and brings back', async () => {
    await start()
    const mail = useMail()
    await press('j')
    await press('j')
    const id = mail.openId!
    await press('s')
    expect(mail.threads.find((t) => t.id === id)!.favourite).toBe(true)
    await press('u')
    expect(mail.threads.find((t) => t.id === id)!.unread).toBe(true)
    await press('h')
    await click(/^Tomorrow morning/)
    expect(mail.threads.some((t) => t.id === id)).toBe(false)
    mail.go('snoozed')
    await settle()
    await press('j')
    await click('Bring back now')
    mail.go('inbox')
    await settle()
    expect(mail.threads.some((t) => t.id === id)).toBe(true)
  })
  it('sorts a conversation and can learn a rule from it', async () => {
    const { api } = await start()
    const mail = useMail()
    await press('j')
    await press('l')
    await control('Sort future mail from this sender the same way').setValue(true)
    await click('Travel', region('Category'))
    expect(mail.detail!.summary.categoryId).toBe('travel')
    expect((await api.rules()).some((r) => r.categoryId === 'travel')).toBe(true)
  })
  it('acts on every selected conversation', async () => {
    await start()
    const mail = useMail()
    await press('j')
    await press('x')
    await press('j')
    await press('x')
    const ids = [...mail.checked]
    expect(ids).toHaveLength(2)
    await click('Archive', region('Actions for selected conversations'))
    expect(mail.threads.some((t) => ids.includes(t.id))).toBe(false)
    expect(mail.checked.size).toBe(0)
    expect(text()).toContain('2 conversations archived')
  })
  it('keeps the conversation and says why when an action fails', async () => {
    await start({ apply: () => Promise.reject(offline) })
    const mail = useMail()
    await press('j')
    const id = mail.openId
    await press('e')
    expect(mail.threads.some((t) => t.id === id)).toBe(true)
    expect(text()).toContain('You are offline.')
  })
})

describe('deleting for good', () => {
  const dialog = () => document.querySelector('dialog')

  /** Starts in Trash with that many conversations in it, newest first. */
  async function trash(count: number) {
    const { api } = await start()
    const mail = useMail()
    const ids = mail.threads.slice(0, count).map((t) => t.id)
    await api.apply(ids, { type: 'delete' })
    mail.go('trash')
    await settle()
    const remains = async (id: number) =>
      api.thread(id).then(
        () => true,
        () => false,
      )
    return { api, mail, ids, remains }
  }
  const ask = () => click('Delete for good', document.querySelector('[role=toolbar]')!)

  it('never turns to the open conversation when the selected one has left Trash', async () => {
    const { api, mail, ids, remains } = await trash(2)
    await mail.open(ids[0]!)
    mail.toggle(ids[1]!)
    await settle()
    await ask()
    expect(dialog()!.textContent).toContain('1 conversation will be removed')
    // Moved on another device.
    await elsewhere(api, [ids[1]!], { type: 'moveToInbox' })
    await vi.waitFor(() => expect(mail.threads.some((t) => t.id === ids[1])).toBe(false))
    await settle()
    if (dialog()) await click('Delete for good', dialog()!)
    expect(await remains(ids[0]!)).toBe(true)
    expect(await remains(ids[1]!)).toBe(true)
    expect(dialog()).toBeNull()
    expect(text()).toContain('That mail is no longer in Trash')
  })
  it('leaves out a selected conversation that has left Trash, and counts again', async () => {
    const { api, mail, ids, remains } = await trash(3)
    mail.toggle(ids[1]!)
    mail.toggle(ids[2]!)
    await settle()
    await ask()
    expect(dialog()!.textContent).toContain('2 conversations will be removed')
    await elsewhere(api, [ids[1]!], { type: 'moveToInbox' })
    await vi.waitFor(() => expect(dialog()!.textContent).toContain('1 conversation will be'))
    await click('Delete for good', dialog()!)
    expect(await Promise.all(ids.map(remains))).toEqual([true, true, false])
  })
  it('deletes what it asked about, whatever is selected by then', async () => {
    const { mail, ids, remains } = await trash(3)
    mail.toggle(ids[1]!)
    await settle()
    await ask()
    mail.toggle(ids[1]!)
    mail.toggle(ids[2]!)
    await settle()
    await click('Delete for good', dialog()!)
    expect(await Promise.all(ids.map(remains))).toEqual([true, false, true])
  })
  it('still deletes an open conversation that a search does not list', async () => {
    const { mail, ids, remains } = await trash(1)
    await mail.open(ids[0]!)
    mail.filter({ search: 'zzzz' })
    await settle()
    expect(mail.threads).toHaveLength(0)
    await ask()
    await mail.refresh()
    await settle()
    await click('Delete for good', dialog()!)
    expect(await remains(ids[0]!)).toBe(false)
  })
  it('closes when an action of your own took the mail out of Trash', async () => {
    const { api, mail, ids, remains } = await trash(1)
    let finish = () => {}
    const waiting = new Promise<void>((done) => (finish = done))
    const apply = api.apply
    api.apply = async (...args) => {
      await waiting
      return apply(...args)
    }
    mail.toggle(ids[0]!)
    await settle()
    await click('Move to Inbox')
    await ask()
    expect(dialog()).not.toBeNull()
    finish()
    await vi.waitFor(() => expect(dialog()).toBeNull())
    expect(await remains(ids[0]!)).toBe(true)
  })
  it('keeps the mail when the answer is no', async () => {
    const { mail, ids, remains } = await trash(1)
    await mail.open(ids[0]!)
    await settle()
    await ask()
    await click('Keep')
    expect(dialog()).toBeNull()
    expect(await remains(ids[0]!)).toBe(true)
  })
  it('deletes nothing and says why when one has moved without the list knowing', async () => {
    const { api, mail, ids, remains } = await trash(2)
    ids.forEach(mail.toggle)
    await settle()
    await ask()
    const threads = api.threads
    api.threads = () => Promise.reject(offline)
    await api.apply([ids[0]!], { type: 'moveToInbox' })
    await settle()
    expect(dialog()!.textContent).toContain('2 conversations will be removed')
    api.threads = threads
    await click('Delete for good', dialog()!)
    expect(text()).toContain('Nothing was deleted.')
    expect(await Promise.all(ids.map(remains))).toEqual([true, true])
    // It asks again, about the one that is still there.
    expect(dialog()!.textContent).toContain('1 conversation will be removed')
    await click('Delete for good', dialog()!)
    expect(dialog()).toBeNull()
    expect(await Promise.all(ids.map(remains))).toEqual([true, false])
  })
  it('stays until the mail is deleted, and then closes before the lists are loaded', async () => {
    const { api, mail, ids, remains } = await trash(2)
    const deleting = held(api.apply)
    const loading = held(api.threads)
    mail.toggle(ids[0]!)
    await settle()
    await ask()
    api.apply = deleting.call
    await click('Delete for good', dialog()!)
    const button = control('Delete for good', dialog()!)
    expect(button.attributes('aria-busy')).toBe('true')
    await click('Keep', dialog()!)
    await leave(dialog()!)
    expect(dialog()!.getAttribute('closedby')).toBe('none')
    // A sync in the meantime neither closes it nor says that the mail has gone.
    await mail.refresh()
    await settle()
    expect(dialog()!.textContent).toContain('1 conversation will be removed')
    expect(deleting.call).toHaveBeenCalledTimes(1)
    api.threads = loading.call
    await deleting.go()
    expect(dialog()).toBeNull()
    await loading.go()
    expect(await remains(ids[0]!)).toBe(false)
    expect(text()).toContain('Conversation deleted for good')
    expect(text()).not.toContain('no longer in Trash')
  })
  it('still asks when the deletion failed, and can try again', async () => {
    const { api, mail, ids, remains } = await trash(1)
    const apply = api.apply
    mail.toggle(ids[0]!)
    await settle()
    await ask()
    api.apply = () => Promise.reject(offline)
    await click('Delete for good', dialog()!)
    expect(text()).toContain('You are offline.')
    const again = control('Delete for good', dialog()!)
    expect(again.attributes('disabled')).toBeUndefined()
    api.apply = apply
    await click('Delete for good', dialog()!)
    expect(dialog()).toBeNull()
    expect(await remains(ids[0]!)).toBe(false)
  })
  it('keeps asking about mail that only a filter hides', async () => {
    const { api, mail, ids } = await trash(1)
    await api.apply(ids, { type: 'markUnread' })
    mail.filter({ unread: true })
    await settle()
    mail.toggle(ids[0]!)
    await settle()
    await ask()
    // Read on another device.
    await elsewhere(api, ids, { type: 'markRead' })
    await vi.waitFor(() => expect(mail.threads).toHaveLength(0))
    await settle()
    expect(dialog()!.textContent).toContain('1 conversation will be removed')
    expect(text()).not.toContain('no longer in Trash')
  })
  it('notices that the open conversation has left Trash in the unread list', async () => {
    const { api, mail, ids } = await trash(1)
    await api.apply(ids, { type: 'markUnread' })
    mail.filter({ unread: true })
    await settle()
    await mail.open(ids[0]!)
    await settle()
    await ask()
    await elsewhere(api, ids, { type: 'moveToInbox' })
    await vi.waitFor(() => expect(dialog()).toBeNull())
    expect(text()).toContain('That mail is no longer in Trash')
  })
  it('looks through all of Trash, not only its first page', async () => {
    const { api, mail, ids } = await trash(3)
    mail.toggle(ids[2]!)
    await settle()
    await ask()
    const threads = api.threads
    api.threads = (query) => threads({ ...query, limit: 1 })
    await mail.refresh()
    await settle()
    expect(dialog()!.textContent).toContain('1 conversation will be removed')
  })
  it.each([
    ['the mail is deleted', () => click('Delete for good', dialog()!)],
    [
      'the mail has left Trash',
      (api: Backend, ids: number[]) => elsewhere(api, ids, { type: 'moveToInbox' }),
    ],
  ])('gives the focus a place once %s', async (_when, end) => {
    const { api, mail, ids } = await trash(1)
    mail.toggle(ids[0]!)
    await settle()
    // A click in a browser moves the focus; here it has to be said.
    const button = [...document.querySelectorAll<HTMLElement>('[role=toolbar] button')].find(
      (b) => b.getAttribute('aria-label') === 'Delete for good',
    )!
    button.focus()
    await ask()
    dialog()!.querySelector('button')!.focus()
    await end(api, ids)
    await vi.waitFor(() => expect(mail.threads).toHaveLength(0))
    await settle()
    expect(dialog()).toBeNull()
    expect(document.activeElement).toBe(region('Reading pane'))
  })
})

describe('unsubscribing', () => {
  /** Two conversations with a list, and how to ask about each. */
  async function lists() {
    const { api } = await start()
    const found: { id: number; sender: string }[] = []
    for (const { id } of useMail().threads) {
      const message = (await api.thread(id)).messages.findLast((m) => m.canUnsubscribe)
      if (message) found.push({ id, sender: message.from.email })
    }
    const ask = async ({ id }: { id: number }) => {
      await useMail().open(id)
      await settle()
      await click('More actions')
      await click(/^Unsubscribe from this list/)
    }
    return { api, ask, first: found[0]!, second: found[1]! }
  }
  const words = () => (dialog()?.textContent ?? 'closed').replace(/\s+/g, ' ')
  const buttons = () =>
    [...dialog()!.querySelectorAll('button')].slice(-2).map((b) => b.textContent!.trim())

  it('names who sent the message, not who began the conversation', async () => {
    const { api, ask, first } = await lists()
    const thread = api.thread
    api.thread = async (id) => {
      const found = await thread(id)
      const participants = [{ name: 'Sam', email: 'began@okafor.example' }]
      return { ...found, summary: { ...found.summary, participants } }
    }
    await ask(first)
    expect(words()).toContain(`Deskpost will ask ${first.sender} to stop.`)
  })
  it('leaves the question about another conversation alone when the first is answered', async () => {
    const { api, ask, first, second } = await lists()
    const request = held(async () => 'done' as const)
    api.unsubscribe = request.call
    await ask(first)
    await click('Unsubscribe', dialog()!)
    await click('Close', dialog()!)
    await ask(second)
    await request.go()
    expect(request.call).toHaveBeenCalledTimes(1)
    expect(words()).toContain('Unsubscribe from this list?')
  })
  it('can be closed while the sender is asked, and leaves other dialogs alone', async () => {
    const { api, ask, first, second } = await lists()
    const request = held(async () => 'done' as const)
    api.unsubscribe = request.call
    await ask(first)
    expect(buttons()).toEqual(['Cancel', 'Unsubscribe'])
    await click('Unsubscribe', dialog()!)
    expect(buttons()).toEqual(['Close', 'Unsubscribe'])
    expect(document.activeElement?.textContent?.trim()).toBe('Close')
    ;(document.activeElement as HTMLElement).click()
    await settle()
    expect(dialog()).toBeNull()

    await ask(second)
    expect(buttons()).toEqual(['Cancel', 'Unsubscribe'])
    await request.go()
    expect(text()).toContain('The sender accepted your request to unsubscribe')
    expect(words()).toContain(`Deskpost will ask ${second.sender} to stop.`)
    expect(request.call).toHaveBeenCalledTimes(1)
  })
  it('asks a sender once, also when the person comes back from Settings meanwhile', async () => {
    const { api, ask, first } = await lists()
    const request = held(async () => 'done' as const)
    api.unsubscribe = request.call
    await ask(first)
    await click('Unsubscribe', dialog()!)
    await click('Close', dialog()!)
    useUi().openSettings('general')
    await settle()
    useUi().screen = 'mail'
    await settle()
    await ask(first)
    expect(buttons()).toEqual(['Close', 'Unsubscribe'])
    await click('Unsubscribe', dialog()!)
    expect(request.call).toHaveBeenCalledTimes(1)
    await request.go()
    expect(dialog()).toBeNull()
  })
  it('stops asking when the message is gone, and says why', async () => {
    const { api, ask, first } = await lists()
    const unsubscribe = vi.spyOn(api, 'unsubscribe')
    await ask(first)
    await elsewhere(api, [first.id], { type: 'delete' })
    await settle()
    // In Trash it is still there.
    expect(words()).toContain(`Deskpost will ask ${first.sender} to stop.`)
    await new Promise((done) => setTimeout(done, 300))
    await elsewhere(api, [first.id], { type: 'deleteForever' })
    await vi.waitFor(() => expect(dialog()).toBeNull())
    expect(useUi().toasts.map((toast) => toast.text)).toEqual([
      'That conversation no longer exists. Refresh the list and try again.',
    ])
    expect(unsubscribe).not.toHaveBeenCalled()
  })
  it('stops asking when only that message has left the conversation', async () => {
    const { api, ask, first } = await lists()
    await ask(first)
    const thread = api.thread
    api.thread = async (id) => {
      const found = await thread(id)
      return { ...found, messages: found.messages.map((m) => ({ ...m, id: m.id + 5000 })) }
    }
    await useMail().refresh()
    await settle()
    expect(dialog()).toBeNull()
    expect(text()).toContain('That message no longer exists')
  })
})

describe('finding mail', () => {
  it('searches, filters unread and says when nothing matches', async () => {
    await start()
    const mail = useMail()
    mail.filter({ search: 'from:priya' })
    await settle()
    expect(mail.threads.map((t) => t.participants.at(-1)!.name)).toEqual([
      'Priya Nair',
      'Priya Nair',
    ])
    mail.filter({ search: 'zzzz' })
    await settle()
    expect(mail.threads).toHaveLength(0)
    mail.filter({ search: '', unread: true })
    await settle()
    expect(mail.threads.length).toBeGreaterThan(0)
    expect(mail.threads.every((t) => t.unread)).toBe(true)
  })
  it('keeps the place in the unread list while a conversation is open', async () => {
    await start()
    const mail = useMail()
    mail.filter({ unread: true })
    await settle()
    const order = mail.threads.map((t) => t.id)
    expect(order.length).toBeGreaterThan(3)
    await mail.open(order[2]!)
    await settle()
    expect(mail.threads.map((t) => t.id)).toEqual(order)
    expect(mail.threads[2]!.unread).toBe(false)
    await press('s')
    expect(mail.threads[2]!.favourite).toBe(true)
    await press('j')
    expect(mail.openId).toBe(order[3])
    expect(mail.threads.map((t) => t.id)).not.toContain(order[2])
    mail.close()
    expect(mail.threads.map((t) => t.id)).not.toContain(order[3])
  })
  it('keeps a selected conversation selected while it holds its place', async () => {
    const { api } = await start()
    const mail = useMail()
    mail.filter({ unread: true })
    await settle()
    const order = mail.threads.map((t) => t.id)
    await mail.open(order[2]!)
    await settle()
    mail.toggleAll()
    const threads = vi.spyOn(api, 'threads')
    await mail.refresh()
    expect(threads).toHaveBeenCalledOnce()
    expect([...mail.checked]).toEqual(order)
    await press('e')
    expect(mail.threads).toHaveLength(0)
  })
  it('takes a deleted conversation out of an unread search at once', async () => {
    await start()
    const mail = useMail()
    mail.filter({ unread: true, search: 'sam' })
    await settle()
    const first = mail.threads[0]!.id
    await mail.open(first)
    await settle()
    expect(mail.threads[0]!.id).toBe(first)
    await press('#')
    expect(mail.threads.map((t) => t.id)).not.toContain(first)
  })
  it('leaves no gap when more is loaded during a refresh', async () => {
    const [sample] = (await createSampleBackend().threads(QUERY)).items
    let rows: ThreadSummary[] = Array.from({ length: 200 }, (_, i) => ({ ...sample!, id: i + 1 }))
    await start({
      // The cursor is the last row seen, as in the store.
      threads: async ({ cursor, limit }) => {
        await new Promise((done) => setTimeout(done, cursor ? 20 : 5))
        const from = cursor ? rows.findIndex((t) => String(t.id) === cursor) + 1 : 0
        const items = rows.slice(from, from + limit)
        const last = items.at(-1)
        return { items, nextCursor: last && last !== rows.at(-1) ? String(last.id) : null }
      },
    })
    const mail = useMail()
    await vi.waitFor(() => expect(mail.threads.length).toBeGreaterThan(0))
    rows = [{ ...sample!, id: 9000 }, ...rows]
    const refreshed = mail.loadThreads(true)
    await Promise.all([refreshed, mail.loadMore()])
    await mail.loadMore()
    const ids = mail.threads.map((t) => t.id)
    expect(ids).toEqual(rows.slice(0, ids.length).map((t) => t.id))
  })
  it('refreshes a long list without cutting it or the selection', async () => {
    const [sample] = (await createSampleBackend().threads(QUERY)).items
    let rows: ThreadSummary[] = Array.from({ length: 330 }, (_, i) => ({ ...sample!, id: i + 1 }))
    // Like the store, it never returns more than 200 at once.
    await start({
      threads: async ({ cursor, limit }) => {
        const from = Number(cursor ?? 0)
        const to = from + Math.min(limit, 200)
        return { items: rows.slice(from, to), nextCursor: to < rows.length ? String(to) : null }
      },
    })
    const mail = useMail()
    while (mail.threads.length < 300) await mail.loadMore()
    mail.toggleAll()
    const selected = mail.checked.size
    expect(selected).toBe(mail.threads.length)
    // One arrives, which pushes the last selected row a place down.
    rows = [{ ...sample!, id: 9000 }, ...rows]
    await mail.refresh()
    expect(mail.threads.length).toBeGreaterThanOrEqual(selected)
    expect(mail.checked.size).toBe(selected)
    // One is gone, so it cannot stay selected.
    rows = rows.filter((t) => t.id !== 5)
    await mail.refresh()
    expect(mail.checked.has(5)).toBe(false)
    expect(mail.checked.size).toBe(selected - 1)
  })
  it('runs commands and searches from the palette', async () => {
    await start()
    const mail = useMail()
    await press('k', { ctrlKey: true })
    expect(text()).not.toContain('Undo')
    const input = control('Type an action or search your mail')
    await input.setValue('go to sent')
    await input.trigger('keydown', { key: 'Enter' })
    await settle()
    expect(mail.place).toBe('sent')
    await press('k', { ctrlKey: true })
    const again = control('Type an action or search your mail')
    await again.setValue('redline')
    await again.trigger('keydown', { key: 'ArrowUp' })
    await again.trigger('keydown', { key: 'ArrowDown' })
    await again.trigger('keydown', { key: 'Enter' })
    await settle()
    expect(mail.search).toBe('redline')
  })
  it('moves between mailboxes, categories and accounts', async () => {
    await start()
    const mail = useMail()
    await click(/^Money/, region('Mailboxes'))
    expect(mail.threads.every((t) => t.categoryId === 'money')).toBe(true)
    await click('All accounts', region('Mailboxes'))
    await click('sam.okafor@postbox.example')
    expect(mail.threads.every((t) => t.accountId === 'home')).toBe(true)
    for (const [keys, place] of [
      ['gs', 'favourites'],
      ['gt', 'sent'],
      ['ge', 'archive'],
      ['gd', 'drafts'],
      ['gi', 'inbox'],
    ] as const) {
      for (const key of keys) await press(key)
      expect(mail.place).toBe(place)
    }
  })
})

describe('writing', () => {
  it('replies under the conversation, to the sender, with the signature', async () => {
    await start()
    await press('j')
    await press('r')
    const compose = useCompose()
    expect(compose.docked).toBe(true)
    expect(region('Reading pane').contains(region('Reply'))).toBe(true)
    expect(compose.draft).toMatchObject({
      to: [{ email: 'priya@nairlegal.example' }],
      subject: 'Re: Contract redline, clause 7',
    })
    expect(compose.draft!.body).toContain('Okafor Design')
  })
  it('answers where the sender asked, and shows that address', async () => {
    const sample = createSampleBackend()
    const list = [{ name: 'Studio list', email: 'list@studio.example' }]
    await start({
      ...sample,
      thread: async (id) => {
        const detail = await sample.thread(id)
        detail.messages.forEach((m) => (m.replyTo = list))
        return detail
      },
    })
    await press('j')
    expect(control('Reply to Studio list').element.tagName).toBe('BUTTON')
    await click(/^to /, region('Reading pane'))
    expect(region('Reading pane').textContent).toContain('list@studio.example')
    await press('a')
    expect(useCompose().draft!.to).toEqual(list)
    expect(useCompose().draft!.cc).toEqual([])
  })
  it('copies a reply to all to the other readers, each once and never to yourself', async () => {
    const sample = createSampleBackend()
    const me = { name: 'Sam Okafor', email: 'sam@okafor.example' }
    const jonas = { name: 'Jonas Weil', email: 'jonas@weilundpartner.example' }
    const amara = { name: 'Amara Osei', email: 'amara@fernhouse.example' }
    await start({
      ...sample,
      thread: async (id) => {
        const detail = await sample.thread(id)
        const again = { name: null, email: 'Jonas@WeilUndPartner.example' }
        detail.messages.forEach((m) =>
          Object.assign(m, { to: [me, jonas], cc: [amara, again, me] }),
        )
        return detail
      },
    })
    await press('j')
    await press('a')
    expect(useCompose().draft).toMatchObject({
      kind: 'replyAll',
      to: [{ email: 'priya@nairlegal.example' }],
      cc: [jonas, amara],
      subject: 'Re: Contract redline, clause 7',
    })
    await useCompose().discard()
    await press('r')
    expect(useCompose().draft).toMatchObject({ kind: 'reply', cc: [] })
  })
  it('writes to the same people again when the message answered is your own', async () => {
    const sample = createSampleBackend()
    const me = { name: 'Sam Okafor', email: 'Sam@Okafor.example' }
    const jonas = { name: 'Jonas Weil', email: 'jonas@weilundpartner.example' }
    const amara = { name: 'Amara Osei', email: 'amara@fernhouse.example' }
    const priya = { name: null, email: 'priya@nairlegal.example' }
    await start({
      ...sample,
      thread: async (id) => {
        const detail = await sample.thread(id)
        Object.assign(detail.messages.at(-1)!, { from: me, to: [amara, jonas], cc: [priya] })
        return detail
      },
    })
    await press('j')
    expect(control('Reply to Amara, Jonas').element.tagName).toBe('BUTTON')
    await press('r')
    expect(useCompose().draft).toMatchObject({ to: [amara, jonas], cc: [] })
    await useCompose().discard()
    await press('a')
    expect(useCompose().draft).toMatchObject({ to: [amara, jonas], cc: [priya] })
  })
  it('says why when a reply cannot be worked out, and opens nothing', async () => {
    const gone = { code: 'not_found', message: 'That message is gone.', retryable: false }
    await start({ reply: () => Promise.reject(gone) })
    await press('j')
    expect(control('Reply', region('Reading pane')).element.tagName).toBe('BUTTON')
    expect(text()).not.toContain('That message is gone.')
    await press('r')
    expect(useCompose().draft).toBeNull()
    expect(text()).toContain('That message is gone.')
    // A forward asks nothing.
    await press('f')
    expect(useCompose().draft).toMatchObject({
      kind: 'forward',
      to: [],
      subject: 'Fwd: Contract redline, clause 7',
      body: '\n\nSam Okafor\nOkafor Design',
    })
  })
  it('answers the visitor when a form on your own website wrote to you', async () => {
    const sample = createSampleBackend()
    const visitor = [{ name: null, email: 'customer@shop.example' }]
    await start({
      ...sample,
      thread: async (id) => {
        const detail = await sample.thread(id)
        const me = { name: 'Site', email: 'sam@okafor.example' }
        detail.messages.forEach((m) => Object.assign(m, { from: me, to: [me], replyTo: visitor }))
        return detail
      },
    })
    await press('j')
    await press('r')
    expect(useCompose().draft!.to).toEqual(visitor)
  })
  it('writes to the same people again after your own message', async () => {
    const { api } = await start()
    const mail = useMail()
    mail.go('sent')
    await settle()
    await press('j')
    const last = (await api.thread(mail.openId!)).messages.at(-1)!
    await press('r')
    expect(useCompose().draft!.to).toEqual(last.to)
  })
  it('keeps the reply when moving to another conversation', async () => {
    await start()
    await press('j')
    await press('r')
    await fill('Message', 'On my way')
    await useMail().step(1)
    await settle()
    const compose = useCompose()
    expect(compose.docked).toBe(false)
    expect((region('Message') as HTMLTextAreaElement).value).toBe('On my way')
  })
  it('sends after the undo delay and can be called back', async () => {
    const { api } = await start()
    await press('c')
    await fill('To', 'ada@lovelace.example')
    await control('To').trigger('keydown', { key: 'Enter' })
    await fill('Subject', 'Lunch')
    await fill('Message', 'Thursday?')
    await click('Send')
    expect((await api.outbox())[0]!.draft.subject).toBe('Lunch')
    await click('Undo')
    expect(await api.outbox()).toHaveLength(0)
    expect(useCompose().draft!.body).toBe('Thursday?')
  })
  it('will not send without a valid recipient', async () => {
    const { api } = await start()
    const send = vi.spyOn(api, 'send')
    await press('c')
    await click('Send')
    expect(text()).toContain('Add at least one recipient.')
    await fill('To', 'nobody')
    await click('Send')
    expect(text()).toContain('"nobody" is not an email address')
    expect(send).not.toHaveBeenCalled()
  })
  it('warns once about a missing subject or a forgotten attachment', async () => {
    const { api } = await start()
    const send = vi.spyOn(api, 'send')
    await press('c')
    await fill('To', 'ada@lovelace.example')
    await fill('Message', 'The plan is attached.')
    await click('Send')
    expect(text()).toContain('has no subject and mentions an attachment, but none is added')
    expect(send).not.toHaveBeenCalled()
    await click('Send')
    expect(send).toHaveBeenCalledOnce()
  })
  it('keeps the message open when sending fails', async () => {
    await start({ send: () => Promise.reject(offline) })
    await press('c')
    await fill('To', 'ada@lovelace.example')
    await fill('Subject', 'Hi')
    await click('Send')
    expect(useCompose().draft!.subject).toBe('Hi')
    expect(text()).toContain('You are offline.')
  })
  it('saves a draft on close, reopens it and discards it', async () => {
    const { api } = await start()
    const before = (await api.drafts()).length
    await press('c')
    await fill('Subject', 'Half an idea')
    await click('Save and close')
    expect(await api.drafts()).toHaveLength(before + 1)
    useMail().go('drafts')
    await settle()
    await click(/Half an idea/)
    await click('Discard draft')
    expect(await api.drafts()).toHaveLength(before)
  })
  it('keeps newer text when the row of the open draft is clicked again', async () => {
    const { api } = await start()
    useMail().go('drafts')
    await settle()
    await click(/Phase two/)
    await fill('Message', 'Newer text')
    await useCompose().save()
    await click(/Phase two/)
    expect(useCompose().draft!.body).toBe('Newer text')
    await click('Save and close')
    expect((await api.drafts())[0]!.body).toBe('Newer text')
  })
  it('never opens an older copy while the list is still loading', async () => {
    const { api } = await start()
    useMail().go('drafts')
    await settle()
    await click(/Phase two/)
    await fill('Message', 'Newer text')
    const drafts = api.drafts
    api.drafts = async () => {
      await new Promise((done) => setTimeout(done, 250))
      return drafts()
    }
    const closed = useCompose().close()
    await vi.waitFor(() => expect(useCompose().draft).toBeNull())
    await control(/Phase two/).trigger('click')
    await closed
    await settle()
    expect(useCompose().draft!.body).toBe('Newer text')
  })
  it('offers a discarded draft again when it could not be opened', async () => {
    const { api } = await start()
    await press('c')
    await fill('Message', 'First')
    await useCompose().save()
    await click('Discard draft')
    await press('c')
    await fill('Message', 'Second')
    const save = api.saveDraft
    api.saveDraft = () => Promise.reject(offline)
    await click('Undo')
    expect(useCompose().draft!.body).toBe('Second')
    api.saveDraft = save
    await click('Undo')
    expect(useCompose().draft!.body).toBe('First')
  })
  it('does not save by itself any more once its store is gone', async () => {
    const saveDraft = vi.fn(() => Promise.reject(offline))
    await start({ saveDraft })
    await press('c')
    await fill('Message', 'On my way')
    useCompose().$dispose()
    await new Promise((done) => setTimeout(done, 1000))
    expect(saveDraft).not.toHaveBeenCalled()
  })
  it('never replaces a message that could not be saved', async () => {
    const { api } = await start({ saveDraft: () => Promise.reject(offline) })
    await press('c')
    await fill('Message', 'Important')
    await press('j')
    await press('r')
    const compose = useCompose()
    const ada = { name: null, email: 'ada@lovelace.example' }
    expect(compose.draft!.body).toBe('Important')
    expect(text()).toContain('You are offline.')
    // Nor does a message called back from the outbox, which is safe in Drafts.
    const waiting = await api.send(
      { ...compose.draft!, id: 0, to: [ada], body: 'Sent before' },
      null,
    )
    await compose.cancel(waiting.id)
    expect(compose.draft!.body).toBe('Important')
    expect(compose.drafts.map((d: Draft) => d.body)).toContain('Sent before')
    expect(text()).toContain('The message you called back is in Drafts')
  })
  it('counts a new draft and lists it once it is saved, while it is still open', async () => {
    const { api } = await start()
    const compose = useCompose()
    const shown = () => useMail().counts.drafts
    const before = shown()
    await press('c')
    await fill('Message', 'Three things')
    expect(shown()).toBe(before)
    expect(await compose.save()).toBe(true)
    expect(shown()).toBe(before + 1)
    expect(compose.drafts.map((d: Draft) => d.id)).toContain(compose.draft!.id)
    // Saved again it is the same one, so nothing is asked for.
    const counts = vi.spyOn(api, 'counts')
    await fill('Message', 'Three more things')
    expect(await compose.save()).toBe(true)
    expect(counts).not.toHaveBeenCalled()
    expect(shown()).toBe(before + 1)
  })
  it('does not claim a queued message was sent', async () => {
    await start()
    await useSettings().update({ undoSendSeconds: 0 })
    await press('c')
    await fill('To', 'ada@lovelace.example')
    await fill('Subject', 'Hi')
    await click('Send')
    expect(text()).toContain('Sending')
    expect(text()).not.toContain('Message sent')
  })
  it('schedules a message and shows it in the outbox', async () => {
    await start()
    await press('c')
    await fill('To', 'ada@lovelace.example')
    await fill('Subject', 'Later')
    await click('Send later')
    await click(/^Tomorrow morning/)
    useMail().go('scheduled')
    await settle()
    expect(region('Outbox').textContent).toContain('Later')
    await click('Cancel and edit')
    expect(useCompose().draft!.subject).toBe('Later')
  })
  it('suggests known people and removes the last one with Backspace', async () => {
    await start()
    await press('c')
    await fill('To', 'pri')
    await control('To').trigger('keydown', { key: 'Enter' })
    expect(useCompose().draft!.to).toMatchObject([{ email: 'priya@nairlegal.example' }])
    await control('To').trigger('keydown', { key: 'Backspace' })
    expect(useCompose().draft!.to).toHaveLength(0)
  })
  it('answers everyone, and forwards without choosing a recipient', async () => {
    await start()
    await press('j')
    await press('a')
    expect(useCompose().draft!.kind).toBe('replyAll')
    await press('f')
    await settle()
    expect(useCompose().draft).toMatchObject({ kind: 'forward', to: [] })
    expect(useCompose().draft!.subject).toMatch(/^Fwd: /)
  })
})

describe('starting', () => {
  it('welcomes a new person, and offers them nothing but their own mail', async () => {
    await start({}, { empty: true })
    expect(text()).toContain('Your email in one app, on your own computer')
    expect(text()).not.toMatch(/sample|look around/i)
    expect(control('Email address')).toBeTruthy()
    expect(control('Continue')).toBeTruthy()
  })
  it('labels invented mail, and sends nobody back to a mailbox of their own', async () => {
    const { api } = await start()
    expect(text()).toContain('Sample mailbox. The people and messages are invented')
    expect(() => control('Leave')).toThrow('No control named Leave')
    const answers = await Promise.all([
      api.addAccount({} as AccountInput).catch((error) => error),
      api.testAccount({} as AccountInput).catch((error) => error),
      api.setAiKey('openai', 'key'),
    ])
    for (const { message } of answers) {
      expect(message).toContain('sample mailbox')
      expect(message).not.toMatch(/leave/i)
    }
  })
  it('explains a mailbox that will not open, then retries', async () => {
    const { api } = await start({ accounts: () => Promise.reject(offline) })
    expect(text()).toContain('Deskpost could not open your mail')
    api.accounts = async () => []
    await click('Try again')
    expect(text()).toContain('Your email in one app, on your own computer')
  })
  it('shows the real address before opening a link', async () => {
    const openExternal = vi.fn(async () => {})
    const events = await listen({ openExternal })
    events['link-clicked']!('https://login.evil.example/bank')
    await settle()
    expect(text()).toContain('login.evil.example')
    expect(openExternal).not.toHaveBeenCalled()
    await click('Open in browser')
    expect(openExternal).toHaveBeenCalledWith('https://login.evil.example/bank')
  })
  it('opens the composer for an email address, never another program', async () => {
    const openExternal = vi.fn(async () => {})
    const events = await listen({ openExternal })
    events['link-clicked']!('mailto:leave@list.example?subject=Unsubscribe%20me&body=a+b')
    await settle()
    expect(useCompose().draft).toMatchObject({
      to: [{ name: null, email: 'leave@list.example' }],
      subject: 'Unsubscribe me',
      body: 'a+b',
    })
    expect(openExternal).not.toHaveBeenCalled()
  })
  it('writes from the account that got the message with the link', async () => {
    const events = await listen()
    const mail = useMail()
    const home = mail.threads.find((t) => t.accountId === 'home')!
    await mail.open(home.id)
    events['link-clicked']!('mailto:leave@list.example')
    await settle()
    expect(useCompose().draft!.accountId).toBe('home')
  })
  it('shows mail even when the credential store does not answer', async () => {
    const locked = { code: 'credential_store', message: 'The keychain is locked.', retryable: true }
    await start({ aiProviders: () => Promise.reject(locked) })
    expect(useMail().threads.length).toBeGreaterThan(0)
    expect(region('Conversations')).toBeTruthy()
    expect(text()).not.toContain('could not open your mail')
    expect(text()).toContain('The keychain is locked.')
  })
  it('shows a failure that happened in the background', async () => {
    const events = await listen()
    events.notice!('"Invoice" was not sent. The server refused it.')
    await settle()
    expect(text()).toContain('"Invoice" was not sent.')
  })
  it('puts a setting back when it cannot be saved', async () => {
    await start({ saveSettings: () => Promise.reject(offline) })
    const settings = useSettings()
    await settings.update({ theme: 'dark' })
    expect(settings.values.theme).toBe('system')
    expect(document.documentElement.dataset.theme).toBe('light')
    expect(body().text()).toContain('You are offline.')
  })
})

const QUERY = {
  view: 'inbox',
  accountId: null,
  categoryId: null,
  search: null,
  unreadOnly: false,
  cursor: null,
  limit: 1,
} as const

/** Starts the app and hands back what it listens for, by event name. */
async function listen(replace: Partial<Backend> = {}) {
  const handlers: Record<string, (payload: unknown) => void> = {}
  await start({
    ...replace,
    on: async (event, handler) => {
      handlers[event] = handler as (payload: unknown) => void
      return () => {}
    },
  })
  return handlers
}

describe('mail that keeps changing', () => {
  it('reloads once at once, then once for everything that came meanwhile', async () => {
    // Apps from earlier tests still end their pause between reloads, and would be counted here.
    await new Promise((done) => setTimeout(done, 300))
    let changed = () => {}
    const sample = createSampleBackend()
    const threads = vi.fn(sample.threads)
    await start({
      threads,
      on: (async (name: string, listener: () => void) => {
        if (name === 'mail-changed') changed = listener
        return () => {}
      }) as Backend['on'],
    })
    threads.mockClear()
    for (let i = 0; i < 20; i++) changed()
    await settle()
    expect(threads).toHaveBeenCalledTimes(1)
    await vi.waitFor(() => expect(threads).toHaveBeenCalledTimes(2))
    await new Promise((done) => setTimeout(done, 400))
    expect(threads).toHaveBeenCalledTimes(2)
  })
})
