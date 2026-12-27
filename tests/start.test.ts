import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Backend } from '@/lib/api'
import { settle, start, text } from './helpers'

/** A mailbox that opens when the test says so. */
function slow() {
  let finish = () => {}
  let fail: (error: unknown) => void = () => {}
  const openMail = vi.fn(
    () =>
      new Promise<void>((done, stop) => {
        finish = done
        fail = stop
      }),
  )
  return { openMail, finish: () => finish(), fail: (error: unknown) => fail(error) }
}

describe('opening the mail', () => {
  // Time still passes by itself, as the helpers wait for it.
  beforeEach(() => void vi.useFakeTimers({ shouldAdvanceTime: true }))
  afterEach(() => void vi.useRealTimers())

  it('asks for nothing else before the mail is open', async () => {
    const mail = slow()
    const early: string[] = []
    const watched = ['settings', 'accounts', 'aiProviders', 'drafts', 'on'] as const
    const { api } = await start({ openMail: mail.openMail })
    for (const name of watched) {
      const call = api[name] as (...args: unknown[]) => unknown
      const spy = (...args: unknown[]) => (early.push(name), call(...args))
      Object.assign(api, { [name]: spy } as Partial<Backend>)
    }
    await settle()
    expect(early).toEqual([])
    mail.finish()
    await settle()
    expect(early).toEqual(expect.arrayContaining([...watched]))
    expect(mail.openMail).toHaveBeenCalledOnce()
    expect(text()).toContain('Inbox')
  })

  it('says what it is doing after a second, and not before', async () => {
    const mail = slow()
    await start({ openMail: mail.openMail })
    const status = document.querySelector('[role=status]')!
    vi.advanceTimersByTime(700)
    await settle()
    expect(text().trim()).toBe('')
    vi.advanceTimersByTime(400)
    await settle()
    // The same element, or a screen reader would not announce it.
    expect(document.querySelector('[role=status]')).toBe(status)
    expect(status.textContent).toBe('Opening your mail')
    mail.finish()
    await settle()
    expect(text()).not.toContain('Opening your mail')
  })
})
