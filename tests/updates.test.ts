import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { watch } from 'vue'
import type { Backend } from '@/lib/api'
import { createSampleBackend } from '@/lib/sample/backend'
import { type SampleUpdate, updateFrom } from '@/lib/sample/updates'
import type { AppError, UpdateRestart, UpdateState } from '@/lib/types'
import { useUpdates } from '@/stores/updates'
import { useUi } from '@/stores/ui'
import { click, control, region, settle, start, text } from './helpers'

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
    ['rights', { place: 'mac', status: { type: 'available', version, offer: 'rights' } }],
    ['unsigned', { place: 'mac', status: { type: 'available', version, offer: 'unsigned' } }],
    ['macTooOld', { status: { type: 'macTooOld', version, needs: '15' } }],
    ['noAnswer', { status: { type: 'noAnswer' } }],
    ['notGenuine', { status: { type: 'notGenuine' } }],
    ['notInstalled', { status: { type: 'notInstalled', version, ready: true, oldApp: null } }],
    [
      'notPutBack',
      { status: { type: 'notInstalled', version, ready: true, oldApp: expect.any(String) } },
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

  it('says once that Sortwren was updated, after the mail opened', async () => {
    const { api, told } = await sample('updated')
    expect(told).toEqual([])
    await api.openMail()
    await api.openMail()
    expect(told.map((state) => state.updatedTo)).toEqual(['0.1.0'])
    expect((await api.updateState()).updatedTo).toBeNull()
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

  it('starts over for a message that comes late, and not for one for tomorrow', async () => {
    const { api, told } = await sample('ready')
    const [draft] = await api.drafts()
    const tomorrow = await api.send(draft!, Date.now() + 24 * HOUR)
    expect(await api.restartToUpdate(false)).toBe('save')
    expect(told).toEqual([])
    await api.send(draft!, null)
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
    ['unchecked', 'Not checked since Sortwren started.', [CHECK], true],
    ['checking', 'Checking for updates', [], false],
    ['upToDate', 'Sortwren is up to date. Checked 5 min ago.', [CHECK, NOTES], false],
    ['downloading', 'Downloading version 0.2.0', [NOTES], false],
    [
      'ready',
      'Version 0.2.0 is ready. It is installed when you restart Sortwren, or the next time you quit. Afterwards, an older version may not be able to open your mail.',
      [RESTART, NOTES],
      true,
    ],
    [
      'readyAgain',
      'Version 0.2.0 is ready. It is installed when you restart Sortwren with the button below.',
      [RESTART, NOTES],
      true,
    ],
    [
      'waiting',
      'Sortwren restarts when your message has left. Until then you can still undo sending.',
      ['Do not restart'],
      false,
    ],
    ['installing', 'Installing. Sortwren restarts by itself.', [], false],
    [
      'deb',
      'Version 0.2.0 is available. Download the package and install it as you did this one.',
      ['Download'],
      true,
    ],
    [
      'location',
      'Version 0.2.0 is available, but Sortwren cannot replace itself where it is now. Move it to the Applications folder and open it there.',
      ['Download'],
      true,
    ],
    [
      'rights',
      'Version 0.2.0 is available, but your user account may not replace Sortwren. Ask an administrator of this Mac to install it.',
      ['Download'],
      true,
    ],
    [
      'unsigned',
      'Version 0.2.0 is available. Download it and replace Sortwren yourself.',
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
      'Sortwren could not get an answer from GitHub. Nothing has changed. Check your connection, then try again.',
      [CHECK],
      true,
    ],
    [
      'notGenuine',
      'The download could not be confirmed as a genuine Sortwren update, so it was not installed. Your version has not changed. Try again later.',
      [CHECK],
      false,
    ],
    ['notInstalled', kept, [RESTART, 'Download'], true],
    ['notInstalledOnQuit', kept, ['Try again', 'Download'], true],
    ['microsoftStore', 'The Microsoft Store keeps Sortwren up to date.', [], false],
    ['snapStore', 'The Snap Store keeps Sortwren up to date.', [], false],
  ])('shows %s', async (name, expected, choices, first) => {
    await about(name)
    expect(status().querySelector('p')!.textContent).toBe(expected)
    expect(buttons()).toEqual(choices)
    expect(primary()).toEqual(first ? choices.slice(0, 1) : [])
  })

  it('names the folder of an app that could not be put back', async () => {
    await about('notPutBack')
    expect(words()).toContain('Version 0.2.0 could not be installed')
    expect(words()).toContain('/private/tmp/Sortwren')
    expect(words()).not.toContain('You still have version')
    expect(buttons()).toEqual([RESTART, 'Download'])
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
    expect(document.querySelector('h1')!.textContent).toBe('Sortwren could not open your mail')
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
    expect(words()).toBe('The Snap Store keeps Sortwren up to date.')
    app.unmount()
    await closed(newer, 'none')
    expect(() => region('Updates')).toThrow()
  })
})
