import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { watch } from 'vue'
import type { Backend } from '@/lib/api'
import Welcome from '@/components/Welcome.vue'
import { createSampleBackend } from '@/lib/sample/backend'
import { type SampleUpdate, updateFrom } from '@/lib/sample/updates'
import type { AppError, UpdateRestart, UpdateState } from '@/lib/types'
import { useCompose } from '@/stores/compose'
import { useUpdates } from '@/stores/updates'
import { useSettings } from '@/stores/settings'
import { useUi } from '@/stores/ui'
import { click, control, fill, press, region, settle, start, text } from './helpers'

const version = '0.2.0'

/** The sample mailbox in one of its states, and what it tells the window from then on. */
async function sample(update?: SampleUpdate, pace?: number) {
  const api = createSampleBackend(Date.now(), { update, pace })
  const told: UpdateState[] = []
  await api.on('update-state', (state) => void told.push(state))
  return { api, told, kinds: () => told.map((state) => state.status.type) }
}

describe('updates of the sample mailbox', () => {
  it.each<[SampleUpdate, Partial<UpdateState>]>([
    ['unchecked', { place: 'mac', status: { type: 'unchecked' } }],
    ['checking', { place: 'mac', status: { type: 'checking' } }],
    ['upToDate', { status: { type: 'upToDate', checkedAt: expect.any(Number) } }],
    ['downloading', { status: { type: 'downloading', version, percent: 40 } }],
    ['ready', { status: { type: 'ready', version, onQuit: true } }],
    ['readyAgain', { status: { type: 'ready', version, onQuit: false } }],
    ['waiting', { status: { type: 'waiting', version } }],
    ['installing', { status: { type: 'installing', version } }],
    ['deb', { place: 'deb', status: { type: 'available', version, offer: 'package' } }],
    ['location', { place: 'mac', status: { type: 'available', version, offer: 'location' } }],
    ['changed', { place: 'mac', status: { type: 'available', version, offer: 'changed' } }],
    ['rights', { place: 'mac', status: { type: 'available', version, offer: 'rights' } }],
    ['unsigned', { place: 'mac', status: { type: 'available', version, offer: 'unsigned' } }],
    ['macTooOld', { status: { type: 'macTooOld', version, needs: '15' } }],
    ['noAnswer', { status: { type: 'noAnswer' } }],
    ['notGenuine', { status: { type: 'notGenuine' } }],
    ['notInstalled', { status: { type: 'notInstalled', version, ready: true, oldApp: null } }],
    [
      'notPutBack',
      { status: { type: 'notInstalled', version, ready: false, oldApp: expect.any(String) } },
    ],
    [
      'notInstalledOnQuit',
      { status: { type: 'notInstalled', version, ready: false, oldApp: null } },
    ],
    ['microsoftStore', { place: 'microsoftStore', status: { type: 'unchecked' } }],
    ['snapStore', { place: 'snapStore', status: { type: 'unchecked' } }],
    ['none', { place: 'none', status: { type: 'unchecked' } }],
  ])('shows %s', async (name, expected) => {
    expect(updateFrom(`#update=${name}`)).toBe(name)
    const { api } = await sample(name)
    expect(await api.updateState()).toEqual({
      place: 'mac',
      version: '0.1.0',
      updatedTo: null,
      failedOnQuit: null,
      ...expected,
    })
  })

  it('starts with the question answered, unless it is asked for', async () => {
    const answer = async (update?: SampleUpdate) =>
      (await (await sample(update)).api.settings()).automaticUpdateChecks
    expect(await answer()).toBe(false)
    expect(await answer('ready')).toBe(false)
    expect(await answer('question')).toBeNull()
    expect(await answer('questionDeb')).toBeNull()
    expect((await (await sample('questionDeb')).api.updateState()).place).toBe('deb')
    for (const hash of ['', '#welcome', '#update=', '#update=toString'])
      expect(updateFrom(hash)).toBeUndefined()
  })

  it('says once that Deskpost was updated, after the mail opened', async () => {
    const { api, told } = await sample('updated')
    expect(told).toEqual([])
    await api.openMail()
    await api.openMail()
    expect(told.map((state) => state.updatedTo)).toEqual(['0.1.0'])
    expect((await api.updateState()).updatedTo).toBeNull()
  })

  it('says that quitting failed once the mail opened, and keeps it for a late window', async () => {
    const { api, told } = await sample('notInstalledOnQuit')
    await api.openMail()
    await api.openMail()
    expect(told.map((state) => state.failedOnQuit)).toEqual([version])
    expect((await api.updateState()).failedOnQuit).toBe(version)
  })

  it.each<SampleUpdate>(['microsoftStore', 'snapStore', 'none'])(
    'refuses everything but the state in %s',
    async (name) => {
      const { api, told } = await sample(name)
      const refused = { code: 'updates_elsewhere' }
      await expect(api.checkForUpdate()).rejects.toMatchObject(refused)
      await expect(api.restartToUpdate(false)).rejects.toMatchObject(refused)
      await expect(api.cancelRestart()).rejects.toMatchObject(refused)
      await expect(api.openUpdatePage()).rejects.toMatchObject(refused)
      expect(told).toEqual([])
    },
  )

  it('finds a made-up version, and does not look again once it is there', async () => {
    const mac = await sample()
    await mac.api.checkForUpdate()
    await settle()
    expect(mac.kinds()).toEqual(['checking', 'downloading', 'downloading', 'downloading', 'ready'])
    await mac.api.checkForUpdate()
    expect(mac.told).toHaveLength(5)

    // The app does not try again on quit what failed there before.
    const failed = await sample('notInstalledOnQuit')
    await failed.api.checkForUpdate()
    await settle()
    expect(failed.told.at(-1)!.status).toEqual({ type: 'ready', version, onQuit: false })

    const deb = await sample('questionDeb')
    await deb.api.checkForUpdate()
    await deb.api.checkForUpdate()
    expect(deb.kinds()).toEqual(['checking', 'available'])

    // Deskpost still cannot replace itself, so nothing is downloaded.
    const changed = await sample('changed')
    await changed.api.checkForUpdate()
    await settle()
    expect(changed.kinds()).toEqual(['checking', 'available'])

    // A new download could not help, and the folder has to stay known.
    const elsewhere = await sample('notPutBack')
    await elsewhere.api.checkForUpdate()
    expect(elsewhere.told).toEqual([])
  })

  it('has nothing to install and no page to open', async () => {
    const { api } = await sample('ready')
    await expect(api.restartToUpdate(true)).rejects.toMatchObject({ code: 'sample' })
    await expect(api.openUpdatePage()).rejects.toMatchObject({ code: 'sample' })
    expect((await api.updateState()).status.type).toBe('ready')
    const early = await sample()
    await expect(early.api.restartToUpdate(false)).rejects.toMatchObject({
      code: 'update_not_ready',
    })
  })
})

describe('restarting the sample mailbox with a message on its way', () => {
  beforeEach(() => void vi.useFakeTimers())
  afterEach(() => void vi.useRealTimers())

  const HOUR = 3_600_000
  /** Has just sent a message, due after the undo time, and asked for a restart. */
  async function sending() {
    const { api, told, kinds } = await sample('ready')
    const [draft] = await api.drafts()
    const item = await api.send(draft!, null)
    const answer = vi.fn()
    const restart = () => void api.restartToUpdate(false).then(answer)
    restart()
    await vi.advanceTimersByTimeAsync(0)
    return { api, told, kinds, draft: draft!, item, answer, restart }
  }

  it('waits until the message has left', async () => {
    const { kinds, answer } = await sending()
    expect(kinds()).toEqual(['waiting'])
    await vi.advanceTimersByTimeAsync(9_000)
    expect(answer).not.toHaveBeenCalled()
    await vi.advanceTimersByTimeAsync(1_000)
    expect(answer).toHaveBeenCalledExactlyOnceWith('save')
    expect(kinds()).toEqual(['waiting'])
  })

  it('ends when the message is taken back, or the wait is ended', async () => {
    const { api, kinds, draft, item, answer, restart } = await sending()
    await api.cancelSend(item.id)
    await vi.advanceTimersByTimeAsync(0)
    expect(answer).toHaveBeenLastCalledWith('ended')
    await api.send(draft, null)
    restart()
    await vi.advanceTimersByTimeAsync(0)
    await api.cancelRestart()
    await vi.advanceTimersByTimeAsync(0)
    expect(answer).toHaveBeenCalledTimes(2)
    expect(answer).toHaveBeenLastCalledWith('ended')
    expect(kinds()).toEqual(['waiting', 'ready', 'waiting', 'ready'])
  })

  it('waits no longer for a message that is erased with its account', async () => {
    const { api, answer } = await sending()
    await api.removeAccount('home')
    await vi.advanceTimersByTimeAsync(0)
    expect(answer).not.toHaveBeenCalled()
    await api.removeAccount('work')
    await vi.advanceTimersByTimeAsync(0)
    expect(answer).toHaveBeenCalledExactlyOnceWith('save')
  })

  it('starts over for a message that comes late, and not for one for tomorrow', async () => {
    const { api, told } = await sample('ready')
    const [draft] = await api.drafts()
    const tomorrow = await api.send(draft!, Date.now() + 24 * HOUR)
    expect(await api.restartToUpdate(false)).toBe('save')
    expect(told).toEqual([])
    await api.send({ ...draft!, id: 0 }, null)
    expect(await api.restartToUpdate(true)).toBe('again')
    const answer = vi.fn()
    void api.restartToUpdate(false).then(answer)
    await api.cancelSend(tomorrow.id)
    await vi.advanceTimersByTimeAsync(0)
    expect(answer).not.toHaveBeenCalled()
  })
})

/** The status with its buttons, in About or on the screen for mail that cannot be opened. */
const status = () => region('Updates')
const words = () => status().textContent!.replace(/\s+/g, ' ').trim()
const buttons = (within: Element = status()) =>
  [...within.querySelectorAll('button')].map((b) => b.textContent!.trim())
const primary = () =>
  [...document.querySelectorAll('button.bg-accent')].map((b) => b.textContent!.trim())
const about = async (update?: SampleUpdate, replace: Partial<Backend> = {}) => {
  const all = await start(replace, { update })
  useUi().openSettings('about')
  await settle()
  return all
}
const newer = { code: 'database_newer', message: 'From a newer version.', retryable: false }

describe('Updates in About', () => {
  const CHECK = 'Check for updates'
  const RESTART = 'Restart to update'
  const NOTES = 'Release notes'
  const kept =
    'Version 0.2.0 could not be installed. You still have version 0.1.0, and your mail has not changed.'

  // The first button is the primary one where the last value says so.
  it.each<[SampleUpdate, string, string[], boolean]>([
    ['unchecked', 'Not checked since Deskpost started.', [CHECK], true],
    ['checking', 'Checking for updates', [], false],
    ['upToDate', 'Deskpost is up to date. Checked 5 min ago.', [CHECK, NOTES], false],
    ['downloading', 'Downloading version 0.2.0', [NOTES], false],
    [
      'ready',
      'Version 0.2.0 is ready. It is installed when you restart Deskpost, or the next time you quit. Afterwards, an older version may not be able to open your mail.',
      [RESTART, NOTES],
      true,
    ],
    [
      'readyAgain',
      'Version 0.2.0 is ready. It could not be installed before, so quitting does not install it. Use the button below.',
      [RESTART, NOTES],
      true,
    ],
    [
      'waiting',
      'Deskpost restarts when your message has left. You can undo sending until it goes out.',
      ['Do not restart'],
      false,
    ],
    ['installing', 'Installing. Deskpost restarts by itself.', [], false],
    [
      'deb',
      'Version 0.2.0 is available. Download the package and install it as you did this one.',
      ['Download'],
      true,
    ],
    [
      'location',
      'Version 0.2.0 is available, but Deskpost cannot replace itself where it is now. Move it to the Applications folder and open it there.',
      ['Download'],
      true,
    ],
    [
      'changed',
      'Deskpost was replaced on this Mac while it was running. Quit it and open it again.',
      [],
      false,
    ],
    [
      'rights',
      'Version 0.2.0 is available, but your user account may not replace Deskpost. Ask an administrator of this Mac to install it.',
      ['Download'],
      true,
    ],
    [
      'unsigned',
      'Version 0.2.0 is available. Download it and replace Deskpost yourself.',
      ['Download'],
      true,
    ],
    [
      'macTooOld',
      'Version 0.2.0 needs macOS 15 or later. You can go on using the version you have, but it gets no more fixes.',
      [],
      false,
    ],
    [
      'noAnswer',
      'Deskpost could not get an answer from GitHub. Nothing has changed. Check your connection, then try again.',
      [CHECK],
      true,
    ],
    [
      'notGenuine',
      'The download could not be confirmed as a genuine Deskpost update, so it was not installed. Your version has not changed. Try again later.',
      [CHECK],
      false,
    ],
    ['notInstalled', kept, [RESTART, 'Download'], true],
    ['notInstalledOnQuit', kept, ['Try again', 'Download'], true],
    ['microsoftStore', 'The Microsoft Store keeps Deskpost up to date.', [], false],
    ['snapStore', 'The Snap Store keeps Deskpost up to date.', [], false],
  ])('shows %s', async (name, expected, choices, first) => {
    await about(name)
    expect(status().querySelector('p')!.textContent).toBe(expected)
    expect(buttons()).toEqual(choices)
    expect(primary()).toEqual(first ? choices.slice(0, 1) : [])
  })

  it('names the folder of an app that could not be put back', async () => {
    await about('notPutBack')
    expect(words()).toContain('Version 0.2.0 could not be installed')
    expect(words()).toContain('/private/tmp/Deskpost')
    expect(words()).not.toContain('You still have version')
    // Trying again cannot work, as the app is not in its place.
    expect(buttons()).toEqual(['Download'])
  })

  it('has no such group in a build that nobody updates', async () => {
    await about('none')
    expect(text()).toContain('Version 0.1.0')
    expect(() => region('Updates')).toThrow()
  })

  it('shows how far the download is', async () => {
    await about('downloading')
    const bar = status().querySelector('[role=progressbar]')!
    expect(bar.getAttribute('aria-label')).toBe('Downloading version 0.2.0')
    expect(bar.getAttribute('aria-valuenow')).toBe('40')
  })

  it('checks, and keeps the focus there while the button is gone', async () => {
    await about('unchecked')
    ;(control(CHECK, status()).element as HTMLElement).focus()
    const shown: string[] = []
    watch(
      () => useUpdates().state!.status.type,
      (type) => shown.push(type),
    )
    await click(CHECK, status())
    expect(shown).toContain('checking')
    expect(words()).toContain('Version 0.2.0 is ready.')
    expect(status().contains(document.activeElement)).toBe(true)
  })

  it('opens the release page, and says why when it cannot', async () => {
    const { api } = await about('deb')
    const open = vi.spyOn(api, 'openUpdatePage')
    await click('Download')
    expect(open).toHaveBeenCalledOnce()
    expect(text()).toContain('Its new version is made up and has no page.')
  })

  it('ends the wait for a message', async () => {
    const { api } = await about('waiting')
    const cancel = vi.spyOn(api, 'cancelRestart')
    await click('Do not restart')
    expect(cancel).toHaveBeenCalledOnce()
    expect(words()).toContain('Version 0.2.0 is ready.')
  })
})

/** Shows what Rust would say next. */
async function tell(status: UpdateState['status']) {
  useUpdates().state = { ...useUpdates().state!, status }
  await settle()
}

describe('the line in the sidebar', () => {
  const RESTART = 'Restart to update'
  const line = () => region('Updates')
  const narrow = (to: number) => vi.stubGlobal('innerWidth', to)
  afterEach(() => void vi.unstubAllGlobals())

  it.each<[SampleUpdate, string, string, 'restartToUpdate' | 'openUpdatePage' | 'cancelRestart']>([
    ['ready', 'Version 0.2.0 is ready', RESTART, 'restartToUpdate'],
    ['readyAgain', 'Version 0.2.0 is ready', RESTART, 'restartToUpdate'],
    ['deb', 'Version 0.2.0 is available', 'Download', 'openUpdatePage'],
    ['rights', 'Version 0.2.0 is available', 'Download', 'openUpdatePage'],
    ['waiting', 'Deskpost restarts when your message has left', 'Do not restart', 'cancelRestart'],
  ])('says %s, with its button', async (update, expected, button, call) => {
    const { api } = await start({}, { update })
    const called = vi.spyOn(api, call)
    expect(region('Mailboxes').contains(line())).toBe(true)
    expect(line().querySelector('span')!.textContent).toBe(expected)
    expect(buttons(line())).toEqual([button])
    await click(button, line())
    expect(called).toHaveBeenCalled()
  })

  it.each<SampleUpdate>([
    'unchecked',
    'checking',
    'upToDate',
    'downloading',
    'installing',
    'changed',
    'macTooOld',
    'noAnswer',
    'notGenuine',
    'notInstalled',
    'snapStore',
    'none',
  ])('says nothing for %s', async (update) => {
    await start({}, { update })
    expect(line).toThrow()
  })

  it('is in the mailboxes that open over the mail, and stays when it is used there', async () => {
    narrow(800)
    await start({ restartToUpdate: () => new Promise(() => {}) }, { update: 'ready' })
    expect(line).toThrow()
    await click('Mailboxes, update ready')
    await click(RESTART, line())
    expect(line()).toBeTruthy()
    // Above the foot, so that Undo and "Do not restart" can both be reached.
    useUi().toast('Sending')
    await settle()
    expect(document.querySelector('[aria-live=polite].fixed')!.className).toContain('bottom-32')
  })

  it('leaves the focus alone, and keeps it when its own button changes', async () => {
    await start()
    await press('c')
    const field = document.activeElement
    await tell({ type: 'ready', version, onQuit: true })
    expect(document.activeElement).toBe(field)
    ;(control(RESTART, line()).element as HTMLElement).focus()
    await tell({ type: 'waiting', version })
    // Not on the new button, or a second press would undo the first.
    expect(document.activeElement).toBe(line())
    await tell({ type: 'installing', version })
    expect(document.activeElement).toBe(region('Reading pane'))
  })
})

describe('reading out what changed', () => {
  const said = () => [...document.querySelectorAll('.sr-only[role=status]')].at(-1)!
  /** Everything a screen reader gets to read, in order. */
  function listen() {
    const heard: string[] = []
    const observer = new MutationObserver(() => heard.push(said().textContent!))
    observer.observe(said(), { childList: true, characterData: true, subtree: true })
    return heard
  }

  const READY =
    'Version 0.2.0 is ready. It is installed when you restart Deskpost, or the next time you quit. Afterwards, an older version may not be able to open your mail.'
  const UP_TO_DATE = 'Deskpost is up to date. Checked just now.'
  const NO_ANSWER =
    'Deskpost could not get an answer from GitHub. Nothing has changed. Check your connection, then try again.'
  const ready = { type: 'ready', version, onQuit: true } as const
  const upToDate = () => ({ type: 'upToDate', checkedAt: Date.now() }) as const
  const download = async () => {
    for (const percent of [0, 1, 50, 100]) await tell({ type: 'downloading', version, percent })
  }
  /** The app, where the test says what Rust answers. */
  async function quiet() {
    await start({ checkForUpdate: async () => {} })
    expect(said().textContent).toBe('')
    return listen()
  }
  const byHand = async () => {
    useUpdates().check()
    await settle()
  }

  it('says all of a check by hand, each change once, and not each step of a download', async () => {
    const heard = await quiet()
    await byHand()
    await tell({ type: 'checking' })
    await tell(upToDate())
    await byHand()
    await tell({ type: 'checking' })
    await tell({ type: 'noAnswer' })
    await byHand()
    await tell({ type: 'checking' })
    await download()
    await tell(ready)
    await tell({ ...ready })
    expect(heard).toEqual([
      'Checking for updates',
      UP_TO_DATE,
      'Checking for updates',
      NO_ANSWER,
      'Checking for updates',
      'Downloading version 0.2.0',
      READY,
    ])
  })

  it('says that a download failed which began by hand', async () => {
    const heard = await quiet()
    await byHand()
    await tell({ type: 'checking' })
    await download()
    await tell({ type: 'noAnswer' })
    expect(heard.slice(1)).toEqual(['Downloading version 0.2.0', NO_ANSWER])
  })

  it('says nothing of an automatic check that finds nothing', async () => {
    const heard = await quiet()
    for (const result of [upToDate(), { type: 'noAnswer' } as const]) {
      await tell({ type: 'checking' })
      await tell(result)
    }
    expect(heard).toEqual([])
    // Also after one by hand.
    await byHand()
    await tell({ type: 'checking' })
    await tell(upToDate())
    expect(heard).toHaveLength(2)
    await tell({ type: 'checking' })
    await tell({ type: 'noAnswer' })
    expect(heard).toHaveLength(2)
  })

  it('says once what an automatic check found', async () => {
    const heard = await quiet()
    const found = { type: 'available', version, offer: 'rights' } as const
    for (let check = 0; check < 2; check++) {
      await tell({ type: 'checking' })
      await tell({ ...found })
    }
    expect(heard).toEqual([expect.stringContaining('Version 0.2.0 is available')])
    await tell({ type: 'checking' })
    await download()
    await tell(ready)
    expect(heard.slice(1)).toEqual([READY])
  })

  it('says the rest of an automatic check that the user asks for too', async () => {
    const heard = await quiet()
    await tell({ type: 'checking' })
    await byHand()
    await tell(upToDate())
    expect(heard).toEqual(['Checking for updates', UP_TO_DATE])
  })

  it.each<[string, () => Promise<unknown> | void]>([
    ['with the sidebar', () => start()],
    [
      'with the sidebar closed',
      () => {
        vi.stubGlobal('innerWidth', 600)
        return start()
      },
    ],
    ['in Settings', () => about()],
    ['while the mail cannot be opened', () => start({ openMail: () => Promise.reject(newer) })],
  ])('works %s', async (_, open) => {
    await open()
    const region = said()
    await tell({ type: 'notInstalled', version, ready: false, oldApp: '/private/tmp/Deskpost' })
    expect(said()).toBe(region)
    expect(region.textContent).toContain('Version 0.2.0 could not be installed')
    expect(region.textContent).toContain('/private/tmp/Deskpost')
    vi.unstubAllGlobals()
  })
})

describe('restarting for an update', () => {
  it('starts over for a message that comes late', async () => {
    const restartToUpdate = vi
      .fn<Backend['restartToUpdate']>()
      .mockResolvedValueOnce('save')
      .mockResolvedValueOnce('again')
      .mockResolvedValueOnce('save')
      .mockRejectedValueOnce({ code: 'x', message: 'It did not work.', retryable: true })
    await about('ready', { restartToUpdate })
    await click('Restart to update')
    expect(restartToUpdate.mock.calls.flat()).toEqual([false, true, false, true])
    expect(text()).toContain('It did not work.')
  })

  it('says nothing when the user ended it, and runs once at a time', async () => {
    let end: (answer: UpdateRestart) => void = () => {}
    const restartToUpdate = vi.fn(() => new Promise<UpdateRestart>((done) => (end = done)))
    await about('ready', { restartToUpdate })
    await click('Restart to update')
    await click('Restart to update')
    expect(restartToUpdate).toHaveBeenCalledExactlyOnceWith(false)
    end('ended')
    await settle()
    expect(useUi().toasts).toEqual([])
    await click('Restart to update')
    expect(restartToUpdate).toHaveBeenCalledTimes(2)
  })
})

describe('saving before a restart', () => {
  const RESTART = 'Restart to update'
  const failure = { code: 'x', message: 'It did not work.', retryable: true }
  const root = () => document.querySelector('[style*="--sidebar-width"]')!
  /** jsdom does not know `inert`, so Vue writes the value as text. A browser is asked by hand. */
  const inert = (el: Element) => el.getAttribute('inert') === 'true'
  const blocked = () => inert(root())
  const message = () => region('Message') as HTMLTextAreaElement
  /** A call that is answered when the test says so. */
  function later<T>() {
    let resolve: (value: T) => void = () => {}
    let reject: (error: unknown) => void = () => {}
    const promise = new Promise<T>((done, fail) => ([resolve, reject] = [done, fail]))
    return {
      call: vi.fn(() => promise),
      resolve: (value: T) => resolve(value),
      reject: (error: unknown) => reject(error),
    }
  }
  /** A message is being written, and the typing goes on in it. */
  async function writing(replace: Partial<Backend> = {}) {
    const restartToUpdate = vi.fn<Backend['restartToUpdate']>(async (saved) => {
      if (saved) throw failure
      return 'save'
    })
    const all = await start({ restartToUpdate, ...replace }, { update: 'ready' })
    await press('c')
    await fill('Message', 'Not finished')
    message().focus()
    return { ...all, restartToUpdate, cancel: vi.spyOn(all.api, 'cancelRestart') }
  }
  /** Without a click, which would move the focus in a browser too. */
  const restart = async () => {
    void useUpdates().restart()
    await settle()
  }

  it('saves what was typed last, and takes no input until it is over', async () => {
    const save = later<never>()
    const saveDraft = vi.fn<Backend['saveDraft']>()
    const { api, restartToUpdate } = await writing()
    const store = api.saveDraft
    api.saveDraft = saveDraft.mockImplementation(async (draft) => {
      await save.call().catch(() => {})
      return store(draft)
    })
    message().value = 'Not finished yet'
    message().dispatchEvent(new Event('input'))
    await restart()

    expect(blocked()).toBe(true)
    expect(document.activeElement).toBe(document.body)
    expect(saveDraft).toHaveBeenCalledOnce()
    expect(restartToUpdate.mock.calls.flat()).toEqual([false])
    for (const key of ['Escape', 'k', '?']) await press(key, { ctrlKey: key === 'k' })
    expect(useUi().palette || useUi().shortcuts).toBe(false)
    expect(useCompose().draft).not.toBeNull()

    save.reject(null)
    await settle()
    expect(restartToUpdate.mock.calls.flat()).toEqual([false, true])
    expect((await api.drafts())[0]!.body).toBe('Not finished yet')
    expect(text()).toContain('It did not work.')
    expect(blocked()).toBe(false)
    expect(document.activeElement).toBe(message())
    await press('k', { ctrlKey: true })
    expect(useUi().palette).toBe(true)
  })

  it('stays without input while it installs', async () => {
    const install = later<UpdateRestart>()
    await writing({
      restartToUpdate: (saved) => (saved ? install.call() : Promise.resolve('save')),
    })
    await restart()
    expect(install.call).toHaveBeenCalledOnce()
    expect(blocked()).toBe(true)
  })

  it('also blocks an open dialog and an open menu', async () => {
    const install = later<UpdateRestart>()
    await writing({
      restartToUpdate: (saved) => (saved ? install.call() : Promise.resolve('save')),
    })
    await click('Send later')
    useUi().shortcuts = true
    await settle()
    const dialog = document.querySelector('dialog')!
    const menu = document.querySelector('body > [role=dialog]')!
    expect([dialog, menu].map(inert)).toEqual([false, false])
    await restart()
    expect([dialog, menu].map(inert)).toEqual([true, true])
    install.reject(failure)
    await settle()
    expect([dialog, menu].map(inert)).toEqual([false, false])
  })

  it('waits for a message that is just being sent, and keeps its Undo on screen', async () => {
    const queue = later<void>()
    const answers: UpdateRestart[] = ['save', 'again']
    const restartToUpdate = vi.fn(async () => answers.shift() ?? new Promise<never>(() => {}))
    const { api } = await writing({ restartToUpdate })
    const send = api.send
    api.send = async (...all) => {
      await queue.call()
      return send(...all)
    }
    await fill('To', 'ada@lovelace.example')
    await fill('Subject', 'Lunch')
    await click('Send')
    await restart()
    expect(restartToUpdate).toHaveBeenCalledOnce()
    queue.resolve()
    await settle()
    // Rust found the message, so it starts over and waits for it.
    expect(restartToUpdate.mock.calls.flat()).toEqual([false, true, false])
    expect(blocked()).toBe(false)
    await tell({ type: 'waiting', version })
    await click('Undo')
    expect(await api.outbox()).toEqual([])
    expect(useCompose().draft!.subject).toBe('Lunch')
  })

  it('ends when that message could not be sent', async () => {
    const queue = later<never>()
    const { restartToUpdate, cancel } = await writing({ send: queue.call })
    await fill('To', 'ada@lovelace.example')
    await fill('Subject', 'Lunch')
    await click('Send')
    await restart()
    queue.reject(failure)
    await settle()
    expect(text()).toContain('It did not work.')
    expect(text()).toContain('did not restart, because your message could not be sent.')
    expect(restartToUpdate.mock.calls.flat()).toEqual([false])
    expect(cancel).toHaveBeenCalledOnce()
    expect(blocked()).toBe(false)
  })

  it('ends when the draft cannot be saved, but not for an earlier failure alone', async () => {
    const saveDraft = vi.fn<Backend['saveDraft']>().mockRejectedValue(failure)
    const { api, restartToUpdate, cancel } = await writing({ saveDraft })
    await restart()
    expect(text()).toContain('did not restart, because your draft could not be saved.')
    expect(restartToUpdate.mock.calls.flat()).toEqual([false])
    expect(cancel).toHaveBeenCalledOnce()
    expect(blocked()).toBe(false)
    expect(document.activeElement).toBe(message())
    expect(message().value).toBe('Not finished')

    api.saveDraft = async (draft) => ({ ...draft, id: 7 })
    expect(useCompose().saved).toBe('failed')
    await restart()
    expect(restartToUpdate.mock.calls.flat()).toEqual([false, false, true])
    expect(cancel).toHaveBeenCalledOnce()
  })

  it.each(['To', 'Cc', 'Bcc'])('ends for an unfinished address in %s', async (field) => {
    const { restartToUpdate, cancel } = await writing()
    await click('Cc and Bcc')
    await fill(field, 'ada@lovelace.example, grace@')
    ;(control(field).element as HTMLElement).focus()
    await restart()
    expect(text()).toContain(
      `did not restart, because "grace@" in ${field} is not an email address yet.`,
    )
    expect(restartToUpdate.mock.calls.flat()).toEqual([false])
    expect(cancel).toHaveBeenCalledOnce()
    expect((control(field).element as HTMLInputElement).value).toBe('grace@')
    expect(document.activeElement).toBe(control(field).element)
    await fill(field, '')
    await restart()
    expect(restartToUpdate.mock.calls.flat()).toEqual([false, false, true])
  })

  it('saves an address that is complete but was still in the field', async () => {
    const { api } = await writing()
    await fill('To', 'ada@lovelace.example')
    ;(control('To').element as HTMLElement).focus()
    await restart()
    expect((await api.drafts())[0]!.to.map((a) => a.email)).toEqual(['ada@lovelace.example'])
  })

  it('gives the input back when saving never ends', async () => {
    const { restartToUpdate, cancel } = await writing({ saveDraft: () => new Promise(() => {}) })
    vi.useFakeTimers()
    try {
      void useUpdates().restart()
      await vi.advanceTimersByTimeAsync(24_000)
      expect(blocked()).toBe(true)
      // Rust would give up after 30 seconds.
      await vi.advanceTimersByTimeAsync(2_000)
      expect(blocked()).toBe(false)
    } finally {
      vi.useRealTimers()
    }
    expect(text()).toContain('did not restart, because saving took too long.')
    expect(restartToUpdate.mock.calls.flat()).toEqual([false])
    expect(cancel).toHaveBeenCalledOnce()
  })

  it('works without the mail', async () => {
    const restartToUpdate = vi
      .fn<Backend['restartToUpdate']>()
      .mockResolvedValueOnce('save')
      .mockRejectedValueOnce(failure)
    await start({ restartToUpdate, openMail: () => Promise.reject(newer) }, { update: 'ready' })
    await click(RESTART)
    expect(restartToUpdate.mock.calls.flat()).toEqual([false, true])
    expect(text()).toContain('It did not work.')
    expect(blocked()).toBe(false)
  })
})

describe('when the old app could not be put back', () => {
  beforeEach(() => void vi.useFakeTimers({ toFake: ['Date', 'setTimeout', 'clearTimeout'] }))
  afterEach(() => void vi.useRealTimers())
  const texts = () => useUi().toasts.map((t) => t.text)

  it('says where it is until that is closed, as it has to be done before quitting', async () => {
    const message = 'Before you quit, move Deskpost back from this folder: /old/place'
    const failed = { code: 'update_not_put_back', message, retryable: false }
    const usual = { ...failed, code: 'update_not_installed', message: 'It did not work.' }
    for (const error of [usual, failed]) {
      const restartToUpdate = async (saved: boolean) => {
        if (saved) throw error
        return 'save' as const
      }
      const started = start({ restartToUpdate }, { update: 'ready' })
      await vi.advanceTimersByTimeAsync(1000)
      await started
      void useUpdates().restart()
      await vi.advanceTimersByTimeAsync(1000)
      expect(texts()).toEqual([error.message])
      await vi.advanceTimersByTimeAsync(3_600_000)
      expect(texts()).toEqual(error === usual ? [] : [message])
    }
    const pointer = (type: string) =>
      document.querySelector('[role=status] > div')!.dispatchEvent(new Event(type))
    pointer('pointerenter')
    pointer('pointerleave')
    await vi.advanceTimersByTimeAsync(3_600_000)
    expect(texts()).toEqual([message])
    ;(control('Dismiss').element as HTMLElement).click()
    expect(texts()).toEqual([])
  })
})

describe('more messages than there is room for', () => {
  const texts = () => useUi().toasts.map((t) => t.text)

  it('push out the oldest, but never one that stays until it is closed', async () => {
    await start()
    const ui = useUi()
    ui.toast('Usual')
    const lasting = ui.toast('Before you quit', { tone: 'error', ms: Infinity })
    for (const n of [1, 2]) ui.toast(`Notice ${n}`, { tone: 'error' })
    expect(texts()).toEqual(['Before you quit', 'Notice 1', 'Notice 2'])
    for (const n of [3, 4]) ui.toast(`Notice ${n}`, { tone: 'error' })
    expect(texts()).toEqual(['Before you quit', 'Notice 3', 'Notice 4'])
    // Also while the pointer is on one of the others.
    ui.hold(ui.toasts[1]!.id)
    ui.toast('Notice 5')
    expect(texts()).toEqual(['Before you quit', 'Notice 4', 'Notice 5'])
    ui.dismiss(lasting)
    expect(texts()).toEqual(['Notice 4', 'Notice 5'])
  })
})

describe('after an update', () => {
  it('says so once, with the release notes', async () => {
    const { api } = await start({}, { update: 'updated' })
    const open = vi.spyOn(api, 'openUpdatePage')
    expect(useUi().toasts.map((t) => t.text)).toEqual(['Deskpost was updated to 0.1.0'])
    await click('Release notes')
    expect(open).toHaveBeenCalledOnce()
    await tell({ type: 'checking' })
    expect(text()).not.toContain('Deskpost was updated')
  })
})

describe('after an update that could not be installed when the user quit', () => {
  const message = 'Version 0.2.0 could not be installed when you quit.'
  const failed = { type: 'notInstalled', version, ready: false, oldApp: null } as const
  const texts = () => useUi().toasts.map((t) => t.text)
  const news = () => [...document.querySelectorAll('.sr-only[role=status]')].at(-1)!.textContent
  /** Rust, which says this when the mail opens and keeps it in its answer. */
  async function starts(
    after: Partial<UpdateState>,
    { listening = true, ...replace }: Partial<Backend> & { listening?: boolean } = {},
  ) {
    const sampleApi = createSampleBackend()
    let state = await sampleApi.updateState()
    let tell: (state: UpdateState) => void = () => {}
    if (!listening) state = { ...state, ...after }
    return start({
      on: async (event, handler) => {
        if (event === 'update-state') tell = handler as never
        return sampleApi.on(event, handler)
      },
      updateState: async () => state,
      openMail: async () => {
        if (listening) tell((state = { ...state, ...after }))
      },
      ...replace,
    })
  }

  it('says so once, below on the left, and leads to About', async () => {
    await start({}, { update: 'notInstalledOnQuit' })
    expect(texts()).toEqual([message])
    // Nothing else reads it out, and nothing moves the focus.
    expect(document.querySelector('[aria-live=polite].fixed')!.textContent).toContain(message)
    expect(news()).toBe('')
    expect(document.activeElement).toBe(document.body)
    // An automatic check follows, and Rust still has it in each state.
    await tell({ type: 'checking' })
    await tell({ type: 'ready', version, onQuit: false })
    expect(texts()).toEqual([message])
    ;(control('Open About').element as HTMLElement).focus()
    await click('Open About')
    expect(texts()).toEqual([])
    expect(document.querySelector('h1')!.textContent).toBe('About')
    // The next Tab goes on in the page.
    expect(document.activeElement).toBe(document.querySelector('main'))
    expect(words()).toContain('quitting does not install it')
    await tell(failed)
    expect(texts()).toEqual([])
  })

  it('stays when something else can be undone, of which only the newest is offered', async () => {
    await start({}, { update: 'notInstalledOnQuit' })
    for (let n = 0; n < 2; n++) {
      await press('j')
      await press('e')
      expect(texts()).toEqual([message, 'Conversation archived'])
    }
    await click('Undo')
    expect(texts()).toContain(message)
    await click('Open About')
    expect(document.querySelector('h1')!.textContent).toBe('About')
  })

  it('says it also when the window listens late', async () => {
    await starts({ status: failed, failedOnQuit: version }, { listening: false })
    expect(texts()).toEqual([message])
  })

  it('says and reads out nothing that the user knows from an earlier run', async () => {
    await starts({ status: failed })
    expect(texts()).toEqual([])
    expect(news()).toBe('')
    useUi().openSettings('about')
    await settle()
    expect(words()).toContain('Version 0.2.0 could not be installed. You still have')
  })

  it('is read out only once', async () => {
    await starts({ status: failed, failedOnQuit: version })
    expect(texts()).toEqual([message])
    expect(news()).toBe('')
  })

  it('says it whatever else is known by then', async () => {
    const status = { type: 'ready', version, onQuit: false } as const
    await starts({ status, failedOnQuit: version })
    expect(texts()).toEqual([message])
  })

  it('still reads out a later failure in the same run', async () => {
    await start({}, { update: 'notInstalledOnQuit' })
    await tell({ type: 'installing', version })
    await tell({ ...failed, ready: true })
    expect(news()).toContain('Version 0.2.0 could not be installed. You still have')
  })

  it('waits for the answer to the question, and for the first account', async () => {
    const settings = { ...(await createSampleBackend().settings()), automaticUpdateChecks: null }
    const accounts = vi.fn<Backend['accounts']>().mockResolvedValueOnce([])
    accounts.mockResolvedValue(await createSampleBackend().accounts())
    const { app } = await start(
      { settings: async () => settings },
      { update: 'notInstalledOnQuit' },
    )
    expect(document.querySelector('dialog')).not.toBeNull()
    expect(texts()).toEqual([])
    await click('Only when I ask')
    expect(texts()).toEqual([message])
    app.unmount()

    // There is no About during the first run.
    const first = await start({ accounts }, { update: 'notInstalledOnQuit' })
    expect(texts()).toEqual([])
    first.app.findComponent(Welcome).vm.$emit('done')
    await settle()
    expect(texts()).toEqual([message])
  })

  it('says it once when the mail opens only at the second try', async () => {
    let fails = true
    const sampleApi = createSampleBackend()
    await starts(
      { status: failed, failedOnQuit: version },
      {
        listening: false,
        settings: () => (fails ? Promise.reject(newer) : sampleApi.settings()),
      },
    )
    expect(texts()).toEqual([])
    fails = false
    await click('Try again', document.querySelector('main')!)
    expect(texts()).toEqual([message])
  })
})

describe('asking for a check', () => {
  const offered = () => {
    useUi().palette = true
    return settle().then(() =>
      [...document.querySelectorAll('[role=option]')].some((o) =>
        o.textContent!.includes('Check for updates'),
      ),
    )
  }
  /** What the Mac menu does. */
  async function menu(replace: Partial<Backend> = {}) {
    let ask = () => {}
    const checkForUpdate = vi.fn(async () => {})
    await start({
      checkForUpdate,
      on: async (event, handler) => {
        if (event === 'update-asked') ask = () => handler(null as never)
        return () => {}
      },
      ...replace,
    })
    ask()
    await settle()
    return checkForUpdate
  }

  it('opens About from the palette and checks', async () => {
    await start()
    expect(await offered()).toBe(true)
    await click('Check for updates')
    expect(document.querySelector('h1')!.textContent).toBe('About')
    expect(words()).toContain('Version 0.2.0 is ready.')
  })

  it('keeps the folder of an app that could not be put back', async () => {
    await start({}, { update: 'notPutBack' })
    expect(await offered()).toBe(true)
    await click('Check for updates')
    expect(document.querySelector('h1')!.textContent).toBe('About')
    expect(words()).toContain('/private/tmp/Deskpost')
    expect(buttons()).toEqual(['Download'])
  })

  it.each<SampleUpdate>(['microsoftStore', 'snapStore', 'none'])(
    'is not in the palette in %s',
    async (update) => {
      await start({}, { update })
      expect(await offered()).toBe(false)
    },
  )

  it('opens About from the Mac menu and checks', async () => {
    const check = await menu()
    expect(check).toHaveBeenCalledOnce()
    expect(document.querySelector('h1')!.textContent).toBe('About')
  })

  it('only checks from the Mac menu while the mail cannot be opened', async () => {
    const check = await menu({ openMail: () => Promise.reject(newer) })
    expect(check).toHaveBeenCalledOnce()
    expect(document.querySelector('h1')!.textContent).toBe('Deskpost could not open your mail')
    expect(useUi().screen).toBe('mail')
  })
})

describe('listening for updates', () => {
  it('starts before the mail opens and before the first question', async () => {
    const order: string[] = []
    const sampleApi = createSampleBackend()
    await start({
      on: async (event, handler) => {
        order.push(event)
        return sampleApi.on(event, handler)
      },
      updateState: async () => (order.push('updateState'), sampleApi.updateState()),
      openMail: async () => void order.push('openMail'),
    })
    expect(order.slice(0, 4)).toEqual(['update-state', 'update-asked', 'updateState', 'openMail'])
  })

  it('keeps what it was told while the first answer was on its way', async () => {
    const answer = await createSampleBackend().updateState()
    let tell: (state: UpdateState) => void = () => {}
    await start({
      on: async (event, handler) => {
        if (event === 'update-state') tell = handler as never
        return () => {}
      },
      updateState: async () => {
        tell({ ...answer, status: { type: 'checking' } })
        return answer
      },
    })
    expect(useUpdates().state!.status.type).toBe('checking')
  })

  it('opens the mail also when nothing is known about updates', async () => {
    await start({
      updateState: () => Promise.reject({ code: 'x', message: 'No state.', retryable: true }),
    })
    expect(text()).toContain('No state.')
    expect(text()).toContain('Inbox')
  })
})

describe('updates when the mail cannot be opened', () => {
  const closed = (error: AppError, update?: SampleUpdate) =>
    start({ openMail: () => Promise.reject(error) }, { update })

  it('finds a newer version without the mail', async () => {
    await closed(newer)
    expect(text()).toContain('From a newer version.')
    expect(primary()).toEqual(['Check for updates'])
    expect(() => control('Check for updates automatically')).toThrow()
    await click('Check for updates')
    expect(words()).toContain('Version 0.2.0 is ready.')
    expect(primary()).toEqual(['Restart to update'])
  })

  it('keeps "Try again" as the primary button for any other reason', async () => {
    await closed({ ...newer, code: 'database_locked' })
    expect(primary()).toEqual(['Try again'])
    await click('Check for updates')
    expect(buttons()).toEqual(['Restart to update', 'Release notes'])
    expect(primary()).toEqual(['Try again'])
  })

  it('names the store, and shows nothing in a build that nobody updates', async () => {
    const { app } = await closed(newer, 'snapStore')
    expect(words()).toBe('The Snap Store keeps Deskpost up to date.')
    app.unmount()
    await closed(newer, 'none')
    expect(() => region('Updates')).toThrow()
  })
})

describe('the question whether to check automatically', () => {
  const dialog = () => document.querySelector('dialog')
  const answer = () => useSettings().values.automaticUpdateChecks
  const asked = async (update: SampleUpdate = 'question') => {
    const all = await start({}, { update })
    return { ...all, save: vi.spyOn(all.api, 'saveSettings') }
  }

  it.each<[SampleUpdate, string]>([
    [
      'question',
      'Deskpost can ask GitHub for a newer version at each start and every 6 hours. It then downloads the new version and installs it when you restart or quit.',
    ],
    [
      'questionDeb',
      'Deskpost can ask GitHub for a newer version at each start and every 6 hours. It then shows a link to the new version.',
    ],
  ])('says what happens for %s', async (update, first) => {
    await asked(update)
    expect(dialog()!.querySelector('h2')!.textContent).toBe('Check for updates automatically?')
    const said = [...dialog()!.querySelectorAll('p')].map((p) =>
      p.textContent!.replace(/\s+/g, ' ').trim(),
    )
    expect(said).toEqual([
      first,
      'GitHub sees your IP address, but nothing about your mail or accounts. You can change this in Settings, under About.',
    ])
    expect(primary().filter((label) => label !== 'New message')).toEqual([])
    const [no, yes] = ['Only when I ask', 'Check automatically'].map((b) => control(b, dialog()!))
    expect(no!.classes()).toEqual(yes!.classes())
  })

  it.each([
    ['Only when I ask', false],
    ['Check automatically', true],
    ['Close', false],
  ])('takes "%s" as the answer', async (button, expected) => {
    const { save } = await asked()
    await click(button, dialog()!)
    expect(dialog()).toBeNull()
    expect(save).toHaveBeenCalledOnce()
    expect(answer()).toBe(expected)
  })

  it.each(['cancel', 'click'])('takes Escape and a click beside it as no: %s', async (event) => {
    await asked()
    dialog()!.dispatchEvent(new Event(event, { cancelable: true }))
    await settle()
    expect(dialog()).toBeNull()
    expect(answer()).toBe(false)
  })

  it('does not come back in this run when the answer could not be saved', async () => {
    const message = 'There is no disk space left.'
    await start(
      { saveSettings: () => Promise.reject({ code: 'disk_full', message, retryable: true }) },
      { update: 'question' },
    )
    await click('Check automatically', dialog()!)
    expect(dialog()).toBeNull()
    expect(text()).toContain(message)
    expect(answer()).toBeNull()
  })

  it('is not asked after an answer, nor where a store or nobody updates Deskpost', async () => {
    const settings = { ...(await createSampleBackend().settings()), automaticUpdateChecks: null }
    for (const update of ['unchecked', 'ready', 'deb'] as const) {
      const { app } = await start({}, { update })
      expect(dialog()).toBeNull()
      app.unmount()
    }
    for (const update of ['microsoftStore', 'snapStore', 'none'] as const) {
      const { app } = await start({ settings: async () => settings }, { update })
      expect(dialog()).toBeNull()
      app.unmount()
    }
    await start({ settings: async () => settings }, { update: 'deb' })
    expect(dialog()).not.toBeNull()
  })

  it('is not part of the first run, but of the next start', async () => {
    const accounts = vi.fn<Backend['accounts']>().mockResolvedValueOnce([])
    accounts.mockResolvedValue(await createSampleBackend().accounts())
    const { app } = await start({ accounts }, { update: 'question' })
    expect(text()).toContain('Your email in one app, on your own computer')
    expect(dialog()).toBeNull()
    app.findComponent(Welcome).vm.$emit('done')
    await settle()
    expect(text()).toContain('Inbox')
    expect(answer()).toBeNull()
    expect(dialog()).toBeNull()

    app.unmount()
    await start({ accounts }, { update: 'question' })
    expect(dialog()).not.toBeNull()
  })
})

describe('the switch for automatic checks', () => {
  const LABEL = 'Check for updates automatically'
  const on = () => control(LABEL).attributes('aria-checked')

  it('changes the same setting as the question', async () => {
    await about('question')
    await click('Check automatically', document.querySelector('dialog')!)
    expect(on()).toBe('true')
    await click(LABEL)
    expect(on()).toBe('false')
    expect(useSettings().values.automaticUpdateChecks).toBe(false)
  })

  it.each<SampleUpdate>(['microsoftStore', 'snapStore', 'none'])(
    'is not there in %s',
    async (update) => {
      await about(update)
      expect(() => control(LABEL)).toThrow()
    },
  )
})
