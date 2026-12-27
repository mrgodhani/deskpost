import { describe, expect, it, vi } from 'vitest'
import type { Backend } from '@/lib/api'
import type { Account, AccountInput } from '@/lib/types'
import { useMail } from '@/stores/mail'
import { useUi } from '@/stores/ui'
import { click, control, fill, settle, start, text } from './helpers'

const ok = { ok: true, message: 'Connected' }
const no = { ok: false, message: 'The server refused the password.' }
const failed = (message: string) => ({ code: 'test', message, retryable: false })
const both = { google: true, microsoft: true }

/** Accepts every account, and remembers it as the store does. */
function provider<R extends Partial<Backend>>(replace?: R) {
  const added: Account[] = []
  const add = (input: Partial<AccountInput>, auth: Account['auth']): Account => {
    const account = {
      id: `a${added.length}`,
      provider: 'custom',
      username: input.email,
      signature: '',
      aiAutoSort: false,
      aiAutoSortProvider: null,
      createdAt: 0,
      ...input,
      auth,
    } as Account
    added.push(account)
    return account
  }
  return {
    accounts: vi.fn(async () => [...added]),
    testAccount: vi.fn<Backend['testAccount']>(async () => ({ imap: ok, smtp: ok })),
    addAccount: vi.fn<Backend['addAccount']>(async (input) => add(input, 'password')),
    addOauthAccount: vi.fn<Backend['addOauthAccount']>(async (_, email, displayName) =>
      add({ email, displayName }, 'oauth'),
    ),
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
    expect(heading()).toBe('All your email, sorted on your own computer')
    expect(focused()).toBe(control('Email address').element)
    expect(text()).toContain("Used on this computer to find your provider's settings.")
    expect(text()).toContain('There is no Sortwren server.')
    none('Back')
  })
  it('is asked for in Settings too, without the welcome', async () => {
    await start()
    useUi().openSettings('accounts')
    await settle()
    await click('Add account')
    expect(focused()).toBe(control('Email address').element)
    expect(text()).not.toContain('All your email, sorted on your own computer')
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
    expect(text()).toContain('Companies often use Google or Microsoft.')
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
  it('says what each one needs in this copy of the app', async () => {
    await open()
    await click('Choose a provider')
    expect(row('Gmail')).toMatch(/App password$/)
    expect(row('Outlook')).toMatch(/Not available yet$/)
    expect(row('Proton')).toMatch(/Needs Bridge$/)
    expect(row('Other')).toMatch(/Server settings$/)
  })
  it('offers browser sign-in where the app is registered', async () => {
    await open({ oauthStatus: async () => both })
    await click('Choose a provider')
    expect(row('Gmail')).toMatch(/Browser sign-in or app password$/)
    expect(row('Outlook')).toMatch(/Browser sign-in$/)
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
  it('is not used any more once the person has gone back', async () => {
    let answer = () => {}
    const api = await open({
      testAccount: () => new Promise((done) => (answer = () => done({ imap: ok, smtp: ok }))),
    })
    await give('sam@icloud.com')
    await fill('App-specific password', 'secret')
    await click('Connect')
    await click('Back')
    answer()
    await settle()
    expect(api.addAccount).not.toHaveBeenCalled()
  })
})

describe('signing in with the browser', () => {
  it('comes first for Gmail, with an app password as the other way', async () => {
    const api = await open({ oauthStatus: async () => both })
    await give('sam@gmail.com')
    expect(focused()).toBe(control('Sign in with Google').element)
    expect(text()).toContain('Sortwren never sees your password.')
    expect(text()).not.toContain('2-Step Verification')
    await click('Use an app password instead')
    expect(text()).toContain('2-Step Verification must be on')
    expect(focused()).toBe(control('App password').element)
    await click('Sign in with the browser instead')
    await click('Sign in with Google')
    expect(api.addOauthAccount).toHaveBeenCalledWith('google', 'sam@gmail.com', 'sam')
    expect(useMail().accounts).toHaveLength(1)
  })
  it('tells first what Outlook needs, and has no other way', async () => {
    await open({ oauthStatus: async () => both })
    await give('sam@outlook.com')
    expect(text()).toContain('turn on IMAP in Settings')
    none('Use an app password instead')
    expect(control('Sign in with Microsoft')).toBeTruthy()
  })
  it('asks for an address when none was given', async () => {
    const api = await open({ oauthStatus: async () => both })
    await click('Choose a provider')
    await click(/Outlook/)
    await click('Sign in with Microsoft')
    expect(api.addOauthAccount).not.toHaveBeenCalled()
    expect(focused()).toBe(control('Email address').element)
    await fill('Email address', 'sam@okafor.example')
    await click('Sign in with Microsoft')
    expect(api.addOauthAccount).toHaveBeenCalledWith('microsoft', 'sam@okafor.example', 'sam')
  })
  it.each(['Cancel', 'Back', 'Change'])('ends without a message on %s', async (way) => {
    let cancel: (error: unknown) => void = () => {}
    const cancelOauth = vi.fn(async () => cancel({ code: 'oauth_cancelled', message: 'Ended.' }))
    await open({
      oauthStatus: async () => both,
      addOauthAccount: () => new Promise((_, reject) => (cancel = reject)),
      cancelOauth,
    })
    await give('sam@gmail.com')
    await click('Sign in with Google')
    expect(text()).toContain('Waiting for your browser')
    expect(focused()).toBe(control('Cancel').element)
    await click(way)
    expect(cancelOauth).toHaveBeenCalledOnce()
    expect(text()).not.toContain('Ended.')
    expect(focused()).toBe(
      control(way === 'Cancel' ? 'Sign in with Google' : 'Email address').element,
    )
  })
  it('that fails says why and can be tried again', async () => {
    await open({
      oauthStatus: async () => both,
      addOauthAccount: () => Promise.reject({ code: 'oauth', message: 'Google said no.' }),
    })
    await give('sam@gmail.com')
    await click('Sign in with Google')
    expect(document.querySelector('[role=alert]')!.textContent).toContain('Google said no.')
    expect(focused()).toBe(control('Sign in with Google').element)
  })
})

describe('a copy of the app without registrations', () => {
  it('goes straight to the app password for Gmail', async () => {
    await open()
    await give('sam@gmail.com')
    expect(control('App password')).toBeTruthy()
    expect(text()).not.toMatch(/browser|client ID/i)
    expect(text()).toContain('Google may not offer one')
  })
  it('says that Outlook is not possible yet, and offers another address', async () => {
    await open()
    await give('sam@outlook.com')
    expect(text()).toContain('This copy of Sortwren cannot sign in to Microsoft yet')
    expect(text()).toContain('accepts no passwords from mail apps')
    expect(text()).not.toMatch(/client ID/i)
    expect(focused()).toBe(control('Use another address').element)
    await click('Use another address')
    expect(focused()).toBe(control('Email address').element)
  })
  it.each([
    ['google', 'sam@gmail.com', 'Google', 'shh'],
    ['microsoft', 'sam@outlook.com', 'Microsoft', null],
  ] as const)('takes a registration for %s of your own', async (id, address, brand, secret) => {
    const setOauthClient = vi.fn(async () => ({ google: false, microsoft: false, [id]: true }))
    await open({ setOauthClient })
    await give(address)
    await click('Use your own registration')
    await fill(`${brand} OAuth client ID`, 'client-1')
    if (secret) {
      expect(control('Save registration').attributes('disabled')).toBeDefined()
      await fill('Google client secret', secret)
    }
    await click('Save registration')
    expect(setOauthClient).toHaveBeenCalledWith(id, 'client-1', secret)
    expect(focused()).toBe(control(`Sign in with ${brand}`).element)
  })
  it('says why a registration was not saved', async () => {
    await open({ setOauthClient: () => Promise.reject(failed('The keychain is locked.')) })
    await give('sam@outlook.com')
    await click('Use your own registration')
    await fill('Microsoft OAuth client ID', 'client-1')
    await click('Save registration')
    expect(text()).toContain('The keychain is locked.')
    expect(value('Microsoft OAuth client ID')).toBe('client-1')
  })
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
