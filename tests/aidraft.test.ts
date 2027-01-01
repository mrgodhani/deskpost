import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { Backend } from '@/lib/api'
import { createSampleBackend } from '@/lib/sample/backend'
import { useAi } from '@/stores/ai'
import { useCompose } from '@/stores/compose'
import { useUi } from '@/stores/ui'
import { click, control, fill, held, press, region, settle, start, text } from './helpers'

vi.mock('@/lib/support', async (real) => ({
  ...(await real<typeof import('@/lib/support')>()),
  SUPPORT_EMAIL: 'support@sortwren.example',
}))

const SIGNATURE = '\n\nSam Okafor\nOkafor Design'
const INSTRUCTION = 'Instruction for the message'
const ASK = 'Draft the message'
const SEND = 'Send and draft the message'
const ANA = { name: 'Ana Reyes', email: 'ana@reyes.example' }

const panel = () => document.querySelector('section[aria-label="Draft with AI"]')
const footer = () => control('Discard draft').element.closest('footer')!
const message = () => control('Message').element as HTMLTextAreaElement
const key = async (at: Element, key: string, init: KeyboardEventInit = {}) => {
  at.dispatchEvent(new KeyboardEvent('keydown', { key, bubbles: true, cancelable: true, ...init }))
  await settle()
}

/** A new message from the work account, with AI ready and its panel open. */
async function open(replace: Partial<Backend> = {}) {
  const { api } = await start(replace)
  await api.setAiKey('anthropic', 'made-up')
  const { settings } = (await api.aiProviders()).find((p) => p.hasKey)!
  await api.saveAiSettings({ ...settings, conditionsConfirmed: true })
  await useAi().load()
  await press('c')
  const compose = useCompose()
  await click('Draft with AI')
  return { api, compose }
}
async function ask(words = 'Invite her to lunch') {
  await fill(INSTRUCTION, words)
  await control(ASK).element.closest('form')!.requestSubmit()
  await settle()
}

describe('a new message drafted with AI', () => {
  beforeEach(() => void vi.restoreAllMocks())

  it('is asked for, shown before it is sent, and added above the signature', async () => {
    const { api, compose } = await open()
    const [prepare, run, send] = [
      vi.spyOn(api, 'prepareAiMessage'),
      vi.spyOn(api, 'runAi'),
      vi.spyOn(api, 'send'),
    ]
    expect(document.activeElement).toBe(control(INSTRUCTION).element)
    compose.draft!.to = [ANA]
    await fill('Subject', 'Lunch')
    await ask('  Invite her to lunch ')
    expect(prepare).toHaveBeenCalledWith({
      accountId: compose.draft!.accountId,
      to: [ANA],
      subject: 'Lunch',
      instruction: 'Invite her to lunch',
      signed: true,
      provider: 'anthropic',
    })
    expect(run).not.toHaveBeenCalled()
    expect(panel()!.textContent).toContain('What goes to Anthropic')
    expect(panel()!.textContent).toContain('Not the text of the message, and no attachments')
    expect(panel()!.textContent).not.toContain('0 messages')
    vi.spyOn(Element.prototype, 'scrollIntoView').mockImplementation(() => {})
    await click('Read the full text')
    expect(panel()!.querySelector('pre')!.textContent).toContain('| To, names only: Ana Reyes\n')
    await click(SEND)
    expect(run).toHaveBeenCalledOnce()
    // Still only a suggestion.
    expect(compose.draft!.body).toBe(SIGNATURE)
    await click('Add to the message')
    expect(compose.draft!.body).toMatch(
      /^Hello,[^]*\n\nBest regards,\n\nSam Okafor\nOkafor Design$/,
    )
    expect(panel()).toBeNull()
    expect(document.activeElement).toBe(message())
    expect(message().selectionStart).toBe(0)
    expect(send).not.toHaveBeenCalled()
  })

  it.each([
    ['', /suit you\?[^]*Best regards,$/],
    [' \n', /Best regards,$/],
    ['Written by hand', /Best regards,\n\nWritten by hand$/],
    ['\n\n\n\nWritten by hand', /Best regards,\n\nWritten by hand$/],
  ])('keeps what is written already: %j', async (written, expected) => {
    const { compose } = await open()
    await fill('Message', written)
    await ask()
    await click(SEND)
    await click('Add to the message')
    expect(compose.draft!.body).toMatch(expected)
  })

  it('is offered for a new message only', async () => {
    await start()
    await press('j')
    for (const kind of ['r', 'f']) {
      await press(kind)
      expect(control('Discard draft')).toBeTruthy()
      expect(() => control('Draft with AI')).toThrow()
      await click('Save and close')
    }
    await press('c')
    expect(control('Draft with AI')).toBeTruthy()
  })

  it('says how to set AI up when it is off', async () => {
    const { api } = await start()
    const prepare = vi.spyOn(api, 'prepareAiMessage')
    await press('c')
    await click('Draft with AI')
    expect(panel()!.textContent).toContain('AI is off. To use it, add your own key')
    expect(() => control(INSTRUCTION)).toThrow()
    await click('Set up AI')
    expect(useUi().section).toBe('ai')
    expect(prepare).not.toHaveBeenCalled()
  })

  it('needs an instruction', async () => {
    const { api } = await open()
    const prepare = vi.spyOn(api, 'prepareAiMessage')
    expect(control(ASK).attributes('disabled')).toBeDefined()
    await fill(INSTRUCTION, ' \n ')
    expect(control(ASK).attributes('disabled')).toBeDefined()
    await key(control(INSTRUCTION).element, 'Enter', { ctrlKey: true })
    expect(prepare).not.toHaveBeenCalled()
  })

  it('never sends the message with the keys of the panel', async () => {
    const { api, compose } = await open()
    const [send, run] = [vi.spyOn(api, 'send'), vi.spyOn(api, 'runAi')]
    compose.draft!.to = [ANA]
    await fill('Subject', 'Lunch')
    await fill(INSTRUCTION, 'Invite her')
    await key(control(INSTRUCTION).element, 'Enter', { ctrlKey: true })
    expect(control(SEND)).toBeTruthy()
    // The button that asked is gone, and the focus is still in the panel.
    expect(document.activeElement).toBe(panel())
    for (const at of [panel()!, control(SEND).element]) await key(at, 'Enter', { ctrlKey: true })
    expect(run).not.toHaveBeenCalled()
    await click('Cancel')
    expect((control(INSTRUCTION).element as HTMLTextAreaElement).value).toBe('Invite her')
    await key(control(INSTRUCTION).element, 'Escape')
    expect(panel()).toBeNull()
    expect(compose.draft).not.toBeNull()
    expect(send).not.toHaveBeenCalled()
  })

  it('takes the place of the footer, and gives it and the focus back', async () => {
    await start()
    await press('c')
    const button = control('Draft with AI').element as HTMLElement
    button.focus()
    await click('Draft with AI')
    expect(footer().style.display).toBe('none')
    await click('Close', panel()!)
    expect(footer().style.display).toBe('')
    expect(document.activeElement).toBe(button)
  })

  it('ignores an answer that comes after the person gave up on it', async () => {
    const sample = createSampleBackend()
    const { call, go } = held(sample.runAi)
    const { compose } = await open({ ...sample, runAi: call })
    await ask()
    await click(SEND)
    await click('Ignore the answer')
    await go()
    expect(control(INSTRUCTION)).toBeTruthy()
    expect(compose.draft!.body).toBe(SIGNATURE)
  })

  it('does not follow to another message', async () => {
    const { compose } = await open()
    await ask()
    await compose.write([ANA], 'Another', '')
    await settle()
    expect(compose.draft!.subject).toBe('Another')
    expect(panel()).toBeNull()
  })

  it('explains a failure, and prepares the same request again', async () => {
    const busy = { code: 'ai_busy', message: 'Busy.', retryable: true }
    const { api } = await open({ runAi: () => Promise.reject(busy) })
    const prepare = vi.spyOn(api, 'prepareAiMessage')
    await ask()
    await click(SEND)
    expect(panel()!.textContent).toContain('Busy.')
    await click('Try again')
    expect(prepare).toHaveBeenCalledTimes(2)
    expect(prepare.mock.calls[1]).toEqual(prepare.mock.calls[0])
    expect(control(SEND)).toBeTruthy()
  })

  it('says that there is a signature only where one stands in the message', async () => {
    const { api, compose } = await open()
    const prepare = vi.spyOn(api, 'prepareAiMessage')
    const signed = async () => {
      await ask()
      await click('Cancel')
      return prepare.mock.lastCall![0].signed
    }
    expect(await signed()).toBe(true)
    // The sender changes, and the signature of the one before stays.
    await api.updateAccount('home', { signature: '' })
    compose.draft!.accountId = 'home'
    expect(await signed()).toBe(true)
    // As from a click on an address in a mail.
    await compose.write([ANA], 'Lunch', '', 'work')
    await settle()
    await click('Draft with AI')
    expect(await signed()).toBe(false)
  })

  it('keeps the focus while it waits, so that no key reaches the mail behind it', async () => {
    const sample = createSampleBackend()
    const { call, go } = held(sample.runAi)
    await open({ ...sample, runAi: call })
    await ask()
    ;(control(SEND).element as HTMLElement).focus()
    await click(SEND)
    expect(document.activeElement).toBe(panel())
    await go()
    expect(control('Add to the message')).toBeTruthy()
    expect(document.activeElement).toBe(panel())
  })

  it('keeps the answer with the message when it is reported', async () => {
    const { compose } = await open()
    await fill('Subject', 'Lunch')
    await ask()
    await click(SEND)
    await click('Report this answer')
    expect(compose.draft!.subject).toBe('Report of an AI answer')
    expect(panel()).toBeNull()
    const kept = compose.drafts.find((d) => d.subject === 'Lunch')!
    expect(kept.body).toMatch(/^Hello,[^]*Okafor Design$/)
    expect(text()).toContain('Your message is in Drafts, with the answer in it')
  })

  it('is listed with the subject of the message', async () => {
    await open()
    await fill('Subject', 'Lunch on Friday')
    await ask()
    await click(SEND)
    useUi().openSettings('privacy')
    await settle()
    expect(text()).toContain('Lunch on FridayMessage draft, ')
    expect(region('New message')).toBeTruthy()
  })
})
