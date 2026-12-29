import { describe, expect, it, vi } from 'vitest'
import type { Backend, BackendEvents } from '@/lib/api'
import { createSampleBackend } from '@/lib/sample/backend'
import type { Draft } from '@/lib/types'
import { useMail } from '@/stores/mail'
import { useCompose } from '@/stores/compose'
import { click, control, region, settle, start, text } from './helpers'

/** The app on the sample mailbox, and a way to say what Rust says in the background. */
async function listening(replace: Partial<Backend> = {}) {
  const sample = createSampleBackend()
  const handlers = new Map<string, (payload: never) => void>()
  const { api } = await start({
    ...sample,
    on: async (event, handler) => {
      handlers.set(event, handler as never)
      return sample.on(event, handler)
    },
    ...replace,
  })
  const tell = async <K extends keyof BackendEvents>(event: K, payload: BackendEvents[K]) => {
    handlers.get(event)?.(payload as never)
    await settle()
  }
  return { api, sample, tell }
}

/** A draft as an agent's tool leaves it in the store. */
const fromAgent = (id: number, subject: string): Draft => ({
  id,
  accountId: 'work',
  to: [{ name: 'Dana Whitlock', email: 'dana@northlight.example' }],
  cc: [],
  bcc: [],
  subject,
  body: 'Hi Dana,\n\nTomorrow is fine.\n\nSam Okafor\nOkafor Design',
  sourceMessageId: null,
  kind: 'new',
  attachments: [],
  updatedAt: Date.now(),
  writtenBy: 'Claude Code',
})

const BAR = 'Written by Claude Code. Check who it goes to and what it says before you send.'

/** The text of each row of the drafts list. A browser reads its parts with spaces between. */
const rows = () =>
  [...region('Drafts').querySelectorAll('li button')].map((row) =>
    row.textContent!.replace(/\s+/g, ' ').trim(),
  )

async function showDrafts() {
  useMail().go('drafts')
  await settle()
}

const composer = () => document.querySelector('[role=dialog][aria-label]')!

describe('a draft an agent wrote', () => {
  it('is in the list without a restart', async () => {
    const stored: Draft[] = []
    const { sample, tell } = await listening({
      drafts: async () => [...stored, ...(await sample.drafts())],
    })
    await showDrafts()
    expect(text()).not.toContain('Returns page')

    stored.push(fromAgent(950, 'Returns page'))
    await tell('drafts-changed', null)
    expect(region('Drafts').textContent).toContain('Returns page')
  })

  it('says in the list who wrote it, before the subject, and the others say nothing', async () => {
    await start()
    await showDrafts()
    expect(rows()).toHaveLength(2)
    const [own, written] = rows()
    expect(own).toMatch(/^Amara OseiPhase two, a rough range/)
    expect(written).toMatch(/^Tomas LindBy Claude CodeRe: Thursday call, new time/)
    const marks = [...region('Drafts').querySelectorAll('li button > span')].filter(
      (el) => el.textContent === 'By Claude Code',
    )
    expect(marks).toHaveLength(1)
    expect(marks[0]!.classList).toContain('text-ink-3')
  })

  it('lets the name of the agent give way to the subject in a narrow window', async () => {
    await start()
    await showDrafts()
    const [recipient, mark, subject, time] = [
      ...region('Drafts').querySelectorAll('li:nth-child(2) button > span, li:nth-child(2) time'),
    ].map((el) => [...el.classList])
    // Tests have no layout: at 390px the row was 26px wider than the list, with no subject.
    expect(recipient).toContain('shrink-0')
    expect(time).toContain('shrink-0')
    expect(mark).toContain('min-w-0')
    expect(mark).not.toContain('shrink-0')
    expect(subject).toContain('flex-[1_0_3.5rem]')
  })

  it('says in the composer who wrote it, and what to check before sending', async () => {
    await start()
    await showDrafts()
    await click(/By Claude Code/)
    const bar = [...composer().querySelectorAll('p')].find((p) => p.textContent!.trim() === BAR)!
    expect(bar).toBeTruthy()
    // Read with the composer's name when it opens, not only when someone looks for it.
    expect(composer().getAttribute('aria-describedby')).toBe(bar.id)
    // It stands between the message and Send.
    const footer = composer().querySelector('footer')!
    expect(bar.compareDocumentPosition(footer) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    expect(bar.nextElementSibling).toBe(footer)
    expect(text()).toContain(
      'The original message is quoted below this reply when you send, as it arrived. Sortwren adds it. Claude Code did not write it.',
    )
  })

  it("is the person's own once opened, and is shown as it is stored", async () => {
    const sample = createSampleBackend()
    const openDraft = vi.fn(async (id: number) => ({
      ...(await sample.openDraft(id)),
      body: 'Changed since the list was read.',
    }))
    await start({ ...sample, openDraft })
    await showDrafts()
    await click(/By Claude Code/)
    const written = (await sample.drafts()).find((d) => d.writtenBy)!
    expect(openDraft.mock.calls).toEqual([[written.id]])
    expect((control('Message').element as HTMLTextAreaElement).value).toBe(
      'Changed since the list was read.',
    )
  })

  it('keeps its bar after a change, and until it is sent', async () => {
    const { api } = await start()
    await showDrafts()
    await click(/By Claude Code/)
    await control('Message').setValue('Hi Tomas,\n\n15:30 is fine.')
    await click('Save and close')
    expect((await api.drafts()).find((d) => d.writtenBy)?.body).toBe('Hi Tomas,\n\n15:30 is fine.')
    expect(rows()[0]).toMatch(/^Tomas LindBy Claude CodeRe: /)
    await click(/By Claude Code/)
    expect(text()).toContain(BAR)
    await click('Send')
    expect(text()).not.toContain(BAR)
    expect(rows().join()).not.toContain('By Claude Code')
    // Called back, it is a draft again, and still says who wrote it.
    await click('Undo')
    expect(text()).toContain(BAR)
  })

  it('shows the name of the agent as the text it is', async () => {
    const sample = createSampleBackend()
    const name = '<img src=x onerror=alert(1)> & <b>Mail</b>'
    const named = async () =>
      (await sample.drafts()).map((d) => ({ ...d, writtenBy: d.writtenBy && name }))
    await start({
      ...sample,
      drafts: named,
      openDraft: async (id) => (await named()).find((d) => d.id === id)!,
    })
    await showDrafts()
    expect(rows()[1]).toContain(`By ${name}Re:`)
    await click(/^Tomas LindBy /)
    expect(text()).toContain(`Written by ${name}. Check who it goes to`)
    expect(
      document.querySelector('[aria-label=Drafts] img, [role=dialog] img, [role=dialog] b'),
    ).toBeNull()
  })

  it('opens nothing when it is gone, and says so', async () => {
    const sample = createSampleBackend()
    await start({
      ...sample,
      openDraft: async () => {
        throw { code: 'not_found', message: 'That draft no longer exists.', retryable: false }
      },
    })
    await showDrafts()
    await click(/By Claude Code/)
    expect(useCompose().draft).toBeNull()
    expect(text()).toContain('That draft no longer exists.')
  })

  it("is no longer the agent's when discarded and brought back", async () => {
    const { api } = await start()
    await showDrafts()
    await click(/By Claude Code/)
    await click('Discard draft')
    await click('Undo')
    expect(text()).not.toContain('Written by')
    await click('Save and close')
    const drafts = await api.drafts()
    expect(drafts).toHaveLength(2)
    expect(drafts.some((d) => d.writtenBy)).toBe(false)
  })
})

describe('a draft the person wrote', () => {
  it('opens as before, with no bar and nothing asked of Rust', async () => {
    const sample = createSampleBackend()
    const openDraft = vi.fn(sample.openDraft)
    await start({ ...sample, openDraft })
    await showDrafts()
    await click(/^Amara Osei/)
    expect(openDraft).not.toHaveBeenCalled()
    expect(composer().hasAttribute('aria-describedby')).toBe(false)
    expect(text()).not.toContain('Written by')
    expect((control('Message').element as HTMLTextAreaElement).value).toMatch(/^Hi Amara,/)
  })
})
