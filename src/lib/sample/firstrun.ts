import type { Backend } from '../api'
import type * as T from '../types'
import { SAMPLE_THREADS } from './mail'
import { presetFor } from './presets'
import refusals from './refusals.json'
import { clone, fail } from './shared'

/** The one password that no server accepts, to show what happens then. */
const REFUSED = 'refused'
/** What the desktop app says when a server refuses a password, recorded by the tests of crates/mail. */
const REFUSALS = refusals as Partial<Record<string, string>> & { '{host}': string }

/** The order the app reads folders in, and the most it stores at once. See src-tauri/src/sync.rs. */
const FOLDERS = ['inbox', 'sent', 'archive', 'junk', 'trash'] as const
const FIRST_BATCH = 10
const BATCH = 50

/** The sample threads, by their place in the list, as a first fetch brings them. */
function firstFetch(): number[][] {
  return FOLDERS.flatMap((folder) => {
    const newestFirst = [...SAMPLE_THREADS.entries()]
      .filter(([, thread]) => (thread.view ?? 'inbox') === folder)
      .sort(([, a], [, b]) => a.hoursAgo - b.hoursAgo)
      .map(([index]) => index)
    const batches = []
    for (let size = FIRST_BATCH; newestFirst.length; size = BATCH)
      batches.push(newestFirst.splice(0, size))
    return batches
  })
}

const refusal = (host: string) => (REFUSALS[host] ?? REFUSALS['{host}']).replace('{host}', host)

/** What a new person's mailbox lets the first run do. */
interface Mailbox {
  accounts: () => T.Account[]
  add: (account: T.Account) => void
  newId: () => string
  /** Stores a sample thread as mail of this account. */
  receive: (index: number, account: T.Account) => void
  mailChanged: () => void
  report: (accountId: string, phase: T.SyncState['phase']) => void
}

/** The calls that add an account. The full mailbox refuses them. */
export type AddingAccounts = Pick<
  Backend,
  | 'testAccount'
  | 'addAccount'
  | 'addOauthAccount'
  | 'cancelOauth'
  | 'oauthStatus'
  | 'setOauthClient'
>

interface FirstRun {
  adding: AddingAccounts
  /** Ends whatever still arrives for an account. */
  stop: (accountId: string) => void
}

/**
 * Plays connecting an account, and the mail that follows. No server is asked, and neither passwords
 * nor client IDs are kept. `pace` is the time in milliseconds that one step takes.
 */
export function createFirstRun(mailbox: Mailbox, pace: number): FirstRun {
  const arriving = new Map<string, AbortController>()
  const registered: T.OauthStatus = { google: false, microsoft: false }
  let signIn: AbortController | null = null

  /** Waits for some steps. False when it was stopped meanwhile. */
  async function wait(steps: number, { signal }: AbortController) {
    if (pace)
      await new Promise<void>((done) => {
        const timer = setTimeout(done, steps * pace)
        signal.addEventListener('abort', () => {
          clearTimeout(timer)
          done()
        })
      })
    else await null
    return !signal.aborted
  }

  async function fetchMail(account: T.Account, batches: number[][]) {
    const arrival = new AbortController()
    arriving.set(account.id, arrival)
    mailbox.report(account.id, 'syncing')
    for (const batch of batches) {
      if (!(await wait(1, arrival))) return
      for (const index of batch) mailbox.receive(index, account)
      mailbox.mailChanged()
    }
    arriving.delete(account.id)
    mailbox.report(account.id, 'idle')
  }

  /** Adds the account and returns. Its mail arrives afterwards. */
  function connect(
    given: Pick<T.Account, 'provider' | 'auth' | 'imap' | 'smtp'>,
    typed: { email: string; displayName: string; username?: string },
  ): T.Account {
    const email = typed.email.trim()
    const others = mailbox.accounts()
    if (others.some((a) => a.email.toLowerCase() === email.toLowerCase()))
      fail(
        'account_exists',
        'This account is already connected. Change it in Settings, or remove it before adding it again.',
      )
    const account: T.Account = {
      id: mailbox.newId(),
      provider: given.provider,
      email,
      displayName: typed.displayName.trim(),
      username: typed.username?.trim() || email,
      auth: given.auth,
      imap: clone(given.imap),
      smtp: clone(given.smtp),
      signature: '',
      aiAutoSort: false,
      aiAutoSortProvider: null,
      createdAt: Date.now(),
    }
    mailbox.add(account)
    // There is one set of sample mail. A second account finds its inbox empty.
    void fetchMail(account, others.length ? [[]] : firstFetch())
    return clone(account)
  }

  const adding: AddingAccounts = {
    testAccount: async ({ password, imap, smtp }) => {
      await wait(1, new AbortController())
      const check = (host: string, purpose: string): T.CheckResult =>
        password === REFUSED
          ? { ok: false, message: refusal(host) }
          : { ok: true, message: `Signed in to ${host} to ${purpose} mail.` }
      return { imap: check(imap.host, 'receive'), smtp: check(smtp.host, 'send') }
    },
    addAccount: async (input) => {
      if (input.password === REFUSED) fail('sign_in_failed', refusal(input.imap.host))
      return connect({ ...input, auth: 'password' }, input)
    },
    addOauthAccount: async (provider, email, displayName) => {
      if (!registered[provider])
        fail(
          'oauth_not_set_up',
          'This copy of Sortwren is not registered with that provider yet. Add a client ID, or use an app password.',
        )
      // A second attempt replaces a first one left open in the browser.
      signIn?.abort()
      const attempt = (signIn = new AbortController())
      if (!(await wait(4, attempt)))
        fail('oauth_cancelled', 'Sign-in was cancelled. Nothing was changed.')
      const preset = presetFor(email, provider === 'google' ? 'gmail' : 'outlook')
      const { imap, smtp } = preset as { imap: T.ServerConfig; smtp: T.ServerConfig }
      return connect(
        { provider: preset.provider, auth: 'oauth', imap, smtp },
        { email, displayName },
      )
    },
    cancelOauth: async () => signIn?.abort(),
    oauthStatus: async () => ({ ...registered }),
    setOauthClient: async (provider, clientId) => {
      registered[provider] = !!clientId?.trim()
      return { ...registered }
    },
  }

  return {
    adding,
    stop: (accountId) => {
      arriving.get(accountId)?.abort()
      arriving.delete(accountId)
    },
  }
}
