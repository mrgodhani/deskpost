import { describe, expect, it, vi } from 'vitest'
import type { Backend } from '@/lib/api'
import { createSampleBackend } from '@/lib/sample/backend'
import microsoft from '@/lib/sample/microsoft.json'
import type { Account, AccountInput } from '@/lib/types'
import { useMail } from '@/stores/mail'
import { useUi } from '@/stores/ui'
import { click, control, fill, settle, start, text } from './helpers'

const ok = { ok: true, message: 'Connected' }
const no = { ok: false, message: 'The server refused the password.' }
const failed = (message: string) => ({ code: 'test', message, retryable: false })

/** Accepts every account, and remembers it as the store does. */
function provider<R extends Partial<Backend>>(replace?: R) {
  const added: Account[] = []
  const add = (input: AccountInput): Account => {
    const account = {
      id: `a${added.length}`,
      signature: '',
      aiAutoSort: false,
      aiAutoSortProvider: null,
      createdAt: 0,
      ...input,
    } as Account
    added.push(account)
    return account
  }
  return {
    accounts: vi.fn(async () => [...added]),
    testAccount: vi.fn<Backend['testAccount']>(async () => ({ imap: ok, smtp: ok })),
    addAccount: vi.fn<Backend['addAccount']>(async (input) => add(input)),
    openExternal: vi.fn(async () => {}),
    ...replace,
  }
}

const open = async <R extends Partial<Backend>>(replace?: R) => {
  const api = provider(replace)
  await start(api, { empty: true })
  return api
}
/** What the last call of it was given. */
const sent = (call: unknown) => vi.mocked(call as Backend['testAccount']).mock.lastCall![0]
const heading = () =>
  document
    .querySelector('main :is(h1, h2), #conversations h1')!
    .textContent!.replace(/\s+/g, ' ')
    .trim()
const value = (name: string) => (control(name).element as HTMLInputElement).value
const focused = () => document.activeElement
const enter = async (name: string) => {
  ;(control(name).element as HTMLInputElement).form!.requestSubmit()
  await settle()
}
const give = async (address: string) => {
  await fill('Email address', address)
  await enter('Email address')
}
const none = (name: string | RegExp) => expect(() => control(name)).toThrow()

describe('the address', () => {
  it('is the first thing asked for, with the focus in its field', async () => {
    await open()
    expect(heading()).toBe('Your email in one app, on your own computer')
    expect(focused()).toBe(control('Email address').element)
    expect(text()).toContain("Used on this computer to find your provider's settings.")
    expect(text()).toContain('You can add more later.')
    expect(text()).toContain('There is no Deskpost server.')
    none('Back')
  })
  it('says first what sets the app apart, then where mail is kept', async () => {
    await open()
    expect(text()).toMatch(/Sorted with a reason.*Kept on your computer.*AI only if you want it/s)
  })
  it('comes with promises that also hold with automatic sorting on', async () => {
    await open()
    expect(text()).toContain(
      'You see each request before it is sent, unless you turn on automatic sorting.',
    )
    expect(text()).toContain('Kept on your computer')
    expect(text()).not.toContain('Your mail stays here')
  })
  it('is asked for in Settings too, without the welcome', async () => {
    await start()
    useUi().openSettings('accounts')
    await settle()
    await click('Add account')
    expect(focused()).toBe(control('Email address').element)
    expect(text()).not.toContain('Your email in one app, on your own computer')
    await click('Back')
    expect(focused()).toBe(control('Add account').element)
  })
  it.each([
    ['sam@icloud.com', 'Connect iCloud Mail', 'sam@icloud.com'],
    [' Sam Okafor <sam@fastmail.com> ', 'Connect Fastmail', 'sam@fastmail.com'],
    ['sam@gmail.com', 'Connect Gmail', 'sam@gmail.com'],
  ])('%s leads to its sign-in', async (typed, title, address) => {
    await open()
    await give(typed)
    expect(heading()).toBe(title)
    expect(text()).toContain(address)
    none('Email address')
  })
  it.each(['', 'sam', 'sam@icloud', 'a@icloud.com, b@icloud.com'])(
    'stays when it is incomplete: "%s"',
    async (typed) => {
      await open()
      await give(typed)
      expect(text()).toContain('Enter a full address, such as name@example.com')
      expect(control('Email address').attributes('aria-invalid')).toBe('true')
      expect(value('Email address')).toBe(typed)
      expect(focused()).toBe(control('Email address').element)
      await fill('Email address', 'sam@icloud.com')
      expect(text()).not.toContain('Enter a full address')
    },
  )
  it('is caught when it is connected already', async () => {
    await start()
    useUi().openSettings('accounts')
    await settle()
    await click('Add account')
    await give('Sam@Okafor.example')
    expect(text()).toContain('Sam@Okafor.example is already connected.')
    expect(focused()).toBe(control('Email address').element)
  })
  it('stays when the provider cannot be told, and says why', async () => {
    await open({ accountPresetFor: () => Promise.reject(failed('Not a full address.')) })
    await give('sam@icloud.com')
    expect(text()).toContain('Not a full address.')
    expect(value('Email address')).toBe('sam@icloud.com')
  })
  it('can be changed, and the password typed for it is gone then', async () => {
    await open()
    await give('sam@icloud.com')
    await fill('App-specific password', 'secret')
    await click('Change')
    expect(value('Email address')).toBe('sam@icloud.com')
    expect(focused()).toBe(control('Email address').element)
    await enter('Email address')
    expect(value('App-specific password')).toBe('')
  })
})

describe('the provider', () => {
  const row = (name: string) =>
    [...document.querySelectorAll('li button')]
      .find((b) => b.textContent!.includes(name))!
      .textContent!.replace(/\s+/g, ' ')

  it('is asked for when the address does not tell it', async () => {
    await open()
    await give('sam@okafor.example')
    expect(heading()).toBe('Who provides okafor.example?')
    expect(text()).toContain('Companies often use Google.')
    await click(/Fastmail/)
    expect(text()).toContain('sam@okafor.example')
    none('Email address')
    await click('Back')
    expect(heading()).toBe('Who provides okafor.example?')
    await click('Back')
    expect(value('Email address')).toBe('sam@okafor.example')
  })
  it('can be chosen first, and the address is asked for after it', async () => {
    const api = await open()
    await click('Choose a provider')
    expect(heading()).toBe('Who provides your email?')
    expect(text()).not.toContain('Companies often use')
    await click(/iCloud Mail/)
    expect(focused()).toBe(control('Email address').element)
    await fill('App-specific password', 'secret')
    await click('Connect')
    expect(text()).toContain('Enter a full address')
    expect(focused()).toBe(control('Email address').element)
    expect(api.testAccount).not.toHaveBeenCalled()
    await fill('Email address', 'Sam <sam@me.com>')
    await click('Connect')
    expect(sent(api.addAccount).email).toBe('sam@me.com')
  })
  it('keeps half an address that was typed before', async () => {
    await open()
    await fill('Email address', 'sam@')
    await click('Choose a provider')
    await click(/iCloud Mail/)
    expect(value('Email address')).toBe('sam@')
  })
  it('says what each one needs', async () => {
    await open()
    await click('Choose a provider')
    expect(row('Gmail')).toMatch(/App password$/)
    expect(row('GMX')).toMatch(/Password$/)
    expect(row('Proton')).toMatch(/Needs Bridge$/)
    expect(row('Other')).toMatch(/Server settings$/)
  })
  it('chosen far down the list opens its page at the top', async () => {
    await open()
    await click('Choose a provider')
    const scrollTo = vi.spyOn(document.querySelector('main')!, 'scrollTo')
    await click(/^Other/)
    expect(scrollTo).toHaveBeenCalledWith({ top: 0 })
  })
  it('names a work account by its own product', async () => {
    await open()
    await give('sam@okafor.example')
    await click(/Google Workspace/)
    expect(heading()).toBe('Connect Google Workspace')
  })
})

describe('an app password', () => {
  it('is made on one page and pasted on the other, with the keyboard alone', async () => {
    const api = await open()
    await give('sam@icloud.com')
    const password = control('App-specific password')
    expect(focused()).toBe(password.element)
    await click('Open Apple Account')
    expect(api.openExternal).toHaveBeenCalledWith('https://account.apple.com')
    await password.setValue('abcd-efgh')
    await enter('App-specific password')
    expect(sent(api.addAccount)).toMatchObject({
      provider: 'icloud',
      email: 'sam@icloud.com',
      username: 'sam@icloud.com',
      displayName: 'sam',
      password: 'abcd-efgh',
    })
    expect(useMail().accounts).toHaveLength(1)
  })
  it('that is refused leaves everything as it was, and saves nothing', async () => {
    const api = await open({ testAccount: async () => ({ imap: no, smtp: ok }) })
    await give('sam@icloud.com')
    await fill('App-specific password', 'wrong')
    await fill('Your name (optional)', 'Sam')
    const connect = control('Connect').element as HTMLElement
    connect.focus()
    await click('Connect')
    expect(document.querySelector('[role=alert]')!.textContent).toContain(
      'Incoming mail: The server refused the password.',
    )
    expect([value('App-specific password'), value('Your name (optional)')]).toEqual([
      'wrong',
      'Sam',
    ])
    expect(focused()).toBe(control('App-specific password').element)
    expect(api.addAccount).not.toHaveBeenCalled()
  })
  it('that both servers refuse in the same words is explained once', async () => {
    await open({ testAccount: async () => ({ imap: no, smtp: no }) })
    await give('sam@icloud.com')
    await fill('App-specific password', 'wrong')
    await click('Connect')
    expect(document.querySelector('[role=alert]')!.textContent).toBe(
      `Incoming and outgoing mail: ${no.message}`,
    )
  })
  it.each([
    ['sam@gmail.com', 'App password', 'abcd efgh ijkl mnop', 'abcdefghijklmnop'],
    ['sam@gmail.com', 'App password', 'my own pass word', 'my own pass word'],
    ['sam@fastmail.com', 'App password', 'abcd efgh ijkl mnop', 'abcd efgh ijkl mnop'],
  ])('for %s pasted as "%s %s" arrives as "%s"', async (address, label, typed, arrives) => {
    const api = await open()
    await give(address)
    await fill(label, typed)
    await click('Connect')
    expect(sent(api.testAccount).password).toBe(arrives)
    expect(sent(api.addAccount).password).toBe(arrives)
  })
  it('needs server settings only where nobody can know them', async () => {
    await open()
    await give('sam@icloud.com')
    none('IMAP server')
    await click('Back')
    await give('sam@proton.me')
    expect(value('IMAP port')).toBe('1143')
    expect(control('Bridge password')).toBeTruthy()
    await click('Back')
    await give('sam@okafor.example')
    await click(/Other \(IMAP and SMTP\)/)
    expect(heading()).toBe('Connect another account')
    expect(control('IMAP server')).toBeTruthy()
    none('Server settings')
  })
  it('that could not be checked says why, and can be tried again', async () => {
    const testAccount = vi.fn<Backend['testAccount']>(async () => ({ imap: ok, smtp: ok }))
    testAccount.mockRejectedValueOnce(failed('No connection.'))
    const api = await open({ testAccount })
    await give('sam@icloud.com')
    await fill('App-specific password', 'secret')
    await click('Connect')
    expect(document.querySelector('[role=alert]')!.textContent).toBe('No connection.')
    expect(focused()).toBe(control('App-specific password').element)
    expect(api.addAccount).not.toHaveBeenCalled()
    await click('Connect')
    expect(sent(api.addAccount).password).toBe('secret')
    expect(useMail().accounts).toHaveLength(1)
  })
  describe.each(['Back', 'Change'])('is not used any more after %s', (way) => {
    it.each([
      ['accepted', () => Promise.resolve({ imap: ok, smtp: ok })],
      ['refused', () => Promise.resolve({ imap: no, smtp: no })],
      ['not checked', () => Promise.reject(failed('No connection.'))],
    ])('also when it is %s then', async (_, outcome) => {
      let answer = () => {}
      const api = await open({
        testAccount: () =>
          new Promise<void>((done) => (answer = done)).then<Awaited<ReturnType<typeof outcome>>>(
            outcome,
          ),
      })
      await give('sam@icloud.com')
      await fill('App-specific password', 'secret')
      await click('Connect')
      expect(text()).toContain('Checking the connection')
      await click(way)
      answer()
      await settle()
      expect(api.addAccount).not.toHaveBeenCalled()
      expect(text()).not.toMatch(/No connection|refused the password/)
      expect(focused()).toBe(control('Email address').element)
    })
  })
})

/** Mail arrives after connecting, and a late answer to it would end up in the next test. */
const quiet: Partial<Backend> = { on: async () => () => {} }
/** The two places that add an account, with servers that answer as in the sample mailbox. */
describe.each([
  ['on first run', async () => (await start(quiet, { empty: true })).api],
  [
    'in Settings',
    async () => {
      const api = createSampleBackend(Date.now(), { empty: true })
      const server = { host: 'imap.fastmail.com', port: 993, tls: 'implicit' } as const
      await api.addAccount({
        provider: 'fastmail',
        email: 'ada@quill.example',
        displayName: 'Ada',
        username: '',
        password: 'made-up',
        imap: server,
        smtp: server,
      })
      await start({ ...api, ...quiet })
      useUi().openSettings('accounts')
      await settle()
      await click('Add account')
      return api
    },
  ],
])('one way to sign in, %s', (_, open) => {
  const say = (el: Element) => el.textContent!.replace(/\s+/g, ' ').trim()
  const title = () => say(document.querySelector('[role=group] :is(h1, h2)')!)

  it('leads from a Gmail address to its app password in one click', async () => {
    await open()
    await fill('Email address', 'sam@gmail.com')
    await click('Continue')
    expect(title()).toBe('Connect Gmail')
    expect(focused()).toBe(control('App password').element)
    expect(text()).toContain('2-Step Verification must be on')
    expect(text()).toContain('Google may not offer one')
    expect(text()).not.toMatch(/browser|client ID|instead/i)
  })
  it.each(['sam@outlook.com', 'sam@hotmail.co.uk', 'sam@live.com.au', 'sam@msn.com'])(
    'stops %s at its field, and says why',
    async (address) => {
      const api = await open()
      const before = await api.accounts()
      await fill('Email address', address)
      const field = control('Email address')
      // There before it is filled, so that a screen reader reads out what arrives in it.
      const problem = document.getElementById(field.attributes('aria-describedby')!.split(' ')[0]!)!
      expect(problem.getAttribute('role')).toBe('alert')
      expect(say(problem)).toBe('')
      const next = control('Continue')
      ;(next.element as HTMLElement).focus()
      await click('Continue')
      expect(say(problem)).toBe(microsoft.address.message)
      expect(problem.isConnected).toBe(true)
      expect(text().split(microsoft.address.message)).toHaveLength(2)
      expect(field.attributes('aria-invalid')).toBe('true')
      expect(focused()).toBe(field.element)
      expect(value('Email address')).toBe(address)
      expect(next.attributes('disabled')).toBeUndefined()
      expect(document.querySelector('input[type=password]')).toBeNull()
      expect(await api.accounts()).toEqual(before)
    },
  )
  it('goes on once the address is another one', async () => {
    const api = await open()
    const before = await api.accounts()
    await give('sam@outlook.com')
    await fill('Email address', 'sam@fastmail.com')
    expect(text()).not.toContain(microsoft.address.message)
    expect(control('Email address').attributes('aria-invalid')).toBe('false')
    await enter('Email address')
    await fill('App password', 'secret')
    await click('Connect')
    const added = (await api.accounts()).slice(before.length)
    expect(added.map((a) => a.email)).toEqual(['sam@fastmail.com'])
  })
  it('says so again when the same address is given again', async () => {
    await open()
    await give('sam@outlook.com')
    await enter('Email address')
    expect(text()).toContain(microsoft.address.message)
    expect(focused()).toBe(control('Email address').element)
  })
  it('asks for no password either when a provider is chosen for the address', async () => {
    await open()
    await fill('Email address', 'sam@outlook.com')
    await click('Choose a provider')
    await click(/^Other/)
    expect(say(document.querySelector('[role=alert]')!)).toBe(microsoft.address.message)
    expect(document.querySelector('input[type=password]')).toBeNull()
    await click('Back')
    expect(value('Email address')).toBe('sam@outlook.com')
  })
  it('stops at the address too when the provider was chosen before it', async () => {
    const api = await open()
    const before = await api.accounts()
    await click('Choose a provider')
    await click(/Yahoo Mail/)
    const alerts = () => [...document.querySelectorAll('[role=alert]')].map(say).filter(Boolean)
    const field = control('Email address')
    await fill('Email address', 'sam@outlook.com')
    ;(control('App password').element as HTMLElement).focus()
    await settle()
    // Said as soon as the field is left, and the person can still go where they want.
    expect(alerts()).toEqual([microsoft.address.message])
    expect(field.attributes('aria-invalid')).toBe('true')
    expect(focused()).toBe(control('App password').element)

    await fill('App password', 'secret')
    await click('Connect')
    expect(alerts()).toEqual([microsoft.address.message])
    expect(field.element.parentElement!.textContent).toContain(microsoft.address.message)
    expect(focused()).toBe(field.element)
    expect(await api.accounts()).toEqual(before)

    await fill('Email address', 'sam@yahoo.com')
    expect(alerts()).toEqual([])
    await click('Connect')
    const added = (await api.accounts()).slice(before.length)
    expect(added.map((a) => a.email)).toEqual(['sam@yahoo.com'])
  })
  it('says who often provides the address of a company, and who cannot', async () => {
    await open()
    await give('sam@okafor.example')
    expect(title()).toBe('Who provides okafor.example?')
    expect([...document.querySelectorAll('[role=group] p')].map(say)).toEqual([
      'Companies often use Google. Mailboxes at Microsoft 365 cannot be connected. If you are not sure, ask whoever set up your email.',
    ])
  })
  it('offers nine providers, none of them Microsoft', async () => {
    await open()
    await click('Choose a provider')
    const rows = [...document.querySelectorAll('[role=group] li button')].map(say)
    expect(rows).toHaveLength(9)
    expect(rows.join()).not.toMatch(/outlook|microsoft|not available/i)
  })
  it.each(['IMAP server', 'SMTP server'])(
    'refuses a Microsoft %s typed by hand, and saves nothing',
    async (server) => {
      const api = await open()
      const before = await api.accounts()
      await give('sam@okafor.example')
      await click(/^Other/)
      await fill('IMAP server', 'imap.okafor.example')
      await fill('SMTP server', 'smtp.okafor.example')
      await fill(server, 'outlook.office365.com')
      await fill('Password', 'secret')
      await click('Connect')
      expect([...document.querySelectorAll('[role=alert]')].map(say).filter(Boolean)).toEqual([
        microsoft.server.message,
      ])
      expect(focused()).toBe(control('Password').element)
      expect(await api.accounts()).toEqual(before)
    },
  )
})

describe('after connecting', () => {
  it('shows the inbox at once, and asks for everything once', async () => {
    const { api: sample } = await start({}, { empty: true })
    const watched = {
      categories: vi.fn(sample.categories),
      counts: vi.fn(sample.counts),
      threads: vi.fn(sample.threads),
    }
    const api = await open(watched)
    await give('sam@icloud.com')
    await fill('App-specific password', 'secret')
    const calls = [api.accounts, watched.categories, watched.counts, watched.threads]
    calls.forEach((call) => (call as ReturnType<typeof vi.fn>).mockClear())
    await enter('App-specific password')
    expect(heading()).toBe('Inbox')
    for (const call of calls) expect(call).toHaveBeenCalledOnce()
    expect(useUi().toasts).toHaveLength(0)
    expect(focused()).toBe(document.querySelector('#conversations'))
  })
  it('from Settings says that the account was added', async () => {
    const { api: sample } = await start()
    const mine = await sample.accounts()
    const added: Account = { ...mine[0]!, id: 'new', email: 'sam@icloud.com' }
    await start({
      testAccount: async () => ({ imap: ok, smtp: ok }),
      addAccount: async () => (mine.push(added), added),
      accounts: async () => mine,
    })
    useUi().openSettings('accounts')
    await settle()
    await click('Add account')
    await give('sam@icloud.com')
    await fill('App-specific password', 'secret')
    await click('Connect')
    expect(useUi().screen).toBe('mail')
    expect(useMail().accounts).toHaveLength(3)
    expect(text()).toContain('sam@icloud.com added.')
    expect(focused()).toBe(document.querySelector('#conversations'))
  })
  it('offers to try again when the mailbox does not open then', async () => {
    let locked = false
    const api = provider()
    const accounts = api.accounts
    await start(
      {
        ...api,
        accounts: () => (locked ? Promise.reject(failed('Disk is full.')) : accounts()),
      } as Partial<Backend>,
      { empty: true },
    )
    await give('sam@icloud.com')
    await fill('App-specific password', 'secret')
    locked = true
    await click('Connect')
    expect(text()).toContain('Disk is full.')
    locked = false
    await click('Try again')
    expect(heading()).toBe('Inbox')
  })
})
