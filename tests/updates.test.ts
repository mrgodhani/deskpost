import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { createSampleBackend } from '@/lib/sample/backend'
import { type SampleUpdate, updateFrom } from '@/lib/sample/updates'
import type { UpdateState } from '@/lib/types'
import { useUi } from '@/stores/ui'
import { settle, start, text } from './helpers'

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

describe('About', () => {
  const about = async (update: SampleUpdate) => {
    const { app } = await start({}, { update })
    useUi().openSettings('about')
    await settle()
    return app
  }

  it('says which store keeps Sortwren up to date', async () => {
    const app = await about('microsoftStore')
    expect(text()).toContain('The Microsoft Store keeps Sortwren up to date.')
    app.unmount()
    await about('snapStore')
    expect(text()).toContain('The Snap Store keeps Sortwren up to date.')
  })

  it('names no store elsewhere', async () => {
    await about('none')
    expect(text()).toContain('Version 0.1.0')
    expect(text()).not.toContain('up to date')
  })
})
