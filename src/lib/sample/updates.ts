import type { Backend } from '../api'
import type * as T from '../types'
import { clone, fail } from './shared'

const RUNNING = '0.1.0'
/** There is no such version. The sample mailbox contacts nobody. */
const version = '0.2.0'

const available = (offer: T.UpdateOffer): T.UpdateStatus => ({ type: 'available', version, offer })

/** What `/#update=<name>` shows with `pnpm dev`. Everything else shows `unchecked`. */
const STATES = {
  unchecked: { type: 'unchecked' },
  checking: { type: 'checking' },
  upToDate: { type: 'upToDate', checkedAt: Date.now() - 5 * 60_000 },
  downloading: { type: 'downloading', version, percent: 40 },
  ready: { type: 'ready', version, onQuit: true },
  /** Downloaded again, after an earlier run could not install it. */
  readyAgain: { type: 'ready', version, onQuit: false },
  waiting: { type: 'waiting', version },
  installing: { type: 'installing', version },
  /** The only one that a `.deb` has. The next four are on a Mac. */
  deb: available('package'),
  location: available('location'),
  changed: available('changed'),
  rights: available('rights'),
  unsigned: available('unsigned'),
  macTooOld: { type: 'macTooOld', version, needs: '15' },
  noAnswer: { type: 'noAnswer' },
  notGenuine: { type: 'notGenuine' },
  notInstalled: { type: 'notInstalled', version, ready: true, oldApp: null },
  /** The old app is not in its place either, so trying again cannot work. */
  notPutBack: { type: 'notInstalled', version, ready: false, oldApp: '/private/tmp/Deskpost' },
  /** Found at this start. After `openMail`, it also says that this was on quit. */
  notInstalledOnQuit: { type: 'notInstalled', version, ready: false, oldApp: null },
  microsoftStore: { type: 'unchecked' },
  snapStore: { type: 'unchecked' },
  none: { type: 'unchecked' },
  /** Whether to check automatically has not been answered, on a Mac and with a `.deb`. */
  question: { type: 'unchecked' },
  questionDeb: { type: 'unchecked' },
  /** Says after `openMail` that Deskpost was just updated. */
  updated: { type: 'unchecked' },
} satisfies Record<string, T.UpdateStatus>

export type SampleUpdate = keyof typeof STATES

const PLACES: Partial<Record<SampleUpdate, T.UpdatePlace>> = {
  deb: 'deb',
  questionDeb: 'deb',
  microsoftStore: 'microsoftStore',
  snapStore: 'snapStore',
  none: 'none',
}

/** Reads the address of the page. */
export function updateFrom(hash: string): SampleUpdate | undefined {
  const name = hash.replace('#update=', '')
  return Object.hasOwn(STATES, name) ? (name as SampleUpdate) : undefined
}

interface Mailbox {
  /** A message is within its undo time. */
  hasUnsent: () => boolean
  tell: (state: T.UpdateState) => void
}

/** Plays the updates of the app. `pace` is the time in milliseconds that one step takes. */
export function createUpdates(start: SampleUpdate = 'unchecked', pace: number, mailbox: Mailbox) {
  const place = PLACES[start] ?? 'mac'
  /** Not again after it failed there. */
  const onQuit = start !== 'readyAgain' && start !== 'notInstalledOnQuit'
  let status: T.UpdateStatus = STATES[start]
  let updated = start === 'updated'
  let failedOnQuit: string | null = null
  let answer: ((restart: T.UpdateRestart) => void) | null = null

  const state = (): T.UpdateState =>
    clone({ place, version: RUNNING, status, updatedTo: null, failedOnQuit })
  const set = (next: T.UpdateStatus) => {
    status = next
    mailbox.tell(state())
  }
  const step = () => (pace ? new Promise((done) => setTimeout(done, pace)) : null)
  const allowed = () => {
    if (place !== 'mac' && place !== 'deb')
      fail('updates_elsewhere', 'This copy of Deskpost does not look for updates itself.')
  }
  const isReady = () => status.type === 'ready' || (status.type === 'notInstalled' && status.ready)

  async function download() {
    for (const percent of [0, 50, 100]) {
      set({ type: 'downloading', version, percent })
      await step()
    }
    set({ type: 'ready', version, onQuit })
  }

  /** The restart is over, and the update stays ready. */
  function endWait() {
    if (status.type !== 'waiting') return
    set({ type: 'ready', version, onQuit })
    answer?.('ended')
    answer = null
  }

  const calls: Pick<
    Backend,
    'updateState' | 'checkForUpdate' | 'restartToUpdate' | 'cancelRestart' | 'openUpdatePage'
  > = {
    updateState: async () => state(),
    checkForUpdate: async () => {
      allowed()
      const busy = ['checking', 'downloading', 'waiting', 'installing'].includes(status.type)
      const elsewhere = status.type === 'notInstalled' && status.oldApp
      if (busy || elsewhere || isReady() || (place === 'deb' && status.type === 'available')) return
      const before = status
      set({ type: 'checking' })
      await step()
      if (place === 'deb') set(available('package'))
      // What stood in the way still does.
      else if (before.type === 'available') set(before)
      else void download()
    },
    restartToUpdate: async (saved) => {
      allowed()
      if (!isReady() && status.type !== 'waiting')
        fail('update_not_ready', 'No update is ready to install. Check for updates first.')
      if (mailbox.hasUnsent()) {
        if (saved) return 'again'
        set({ type: 'waiting', version })
        return new Promise((done) => (answer = done))
      }
      if (!saved) return 'save'
      endWait()
      return fail('sample', 'This is the sample mailbox, so there is nothing to install.')
    },
    cancelRestart: async () => {
      allowed()
      endWait()
    },
    openUpdatePage: async () => {
      allowed()
      fail('sample', 'This is the sample mailbox. Its new version is made up and has no page.')
    },
  }

  return {
    calls,
    endWait,
    messageLeft: () => {
      if (!answer || mailbox.hasUnsent()) return
      answer('save')
      answer = null
    },
    mailOpened: () => {
      if (updated) mailbox.tell({ ...state(), updatedTo: RUNNING })
      updated = false
      if (start === 'notInstalledOnQuit' && !failedOnQuit) {
        failedOnQuit = version
        mailbox.tell(state())
      }
    },
  }
}
