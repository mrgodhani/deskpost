import { defineStore } from 'pinia'
import { computed, nextTick, onScopeDispose, ref, shallowRef, watch } from 'vue'
import { toAppError, useBackend } from '@/lib/api'
import { restoreFocus } from '@/lib/focus'
import type { UpdateState } from '@/lib/types'
import { oldAppOf, updateText } from '@/lib/updates'
import { useCompose } from './compose'
import { useUi } from './ui'

/** Rust ends a restart 30 seconds after it asked for the draft to be saved. */
const SAVE_LIMIT = 25_000
/** The steps of a check. The others say what it found, or what a restart does. */
const STEPS = ['checking', 'downloading']
/** Not read out for an automatic check, or it would be heard every 6 hours. */
const QUIET = [...STEPS, 'upToDate', 'noAnswer']

/** Newer versions of Sortwren. All of it works without an open mailbox. */
export const useUpdates = defineStore('updates', () => {
  const ui = useUi()
  const compose = useCompose()
  const state = shallowRef<UpdateState>()
  /** False in a build that nobody updates, which then has nothing to show. */
  const shown = computed(() => !!state.value && state.value.place !== 'none')
  /** A store does this itself. */
  const canCheck = computed(() => ['mac', 'deb'].includes(state.value?.place ?? ''))
  /** The user asked for the check that runs. It counts until its result is there. */
  const byHand = ref(false)
  /**
   * Only for what the user can do something about now. The rest is in About. `mark` says it in
   * the name of the Mailboxes button, while the sidebar with the line in it is not there.
   */
  const line = computed(() => {
    const status = state.value?.status
    switch (status?.type) {
      case 'ready':
        return {
          text: `Version ${status.version} is ready`,
          mark: 'update ready',
          button: 'Restart to update',
          run: restart,
        }
      case 'available':
        if (status.offer === 'changed') return null
        return {
          text: `Version ${status.version} is available`,
          mark: 'update available',
          button: 'Download',
          run: openPage,
        }
      case 'waiting':
        return {
          text: 'Sortwren restarts when your message has left',
          mark: 'restart waiting',
          button: 'Do not restart',
          run: cancelRestart,
        }
      default:
        return null
    }
  })
  /** What a screen reader reads out: each change. What is known at the start is none. */
  const news = ref('')
  /**
   * Rust finds this at each start until the version runs. A new failure has a message on screen,
   * which is read out itself, and the user knows the others.
   */
  const fromEarlierRun = ({ status }: UpdateState) =>
    status.type === 'notInstalled' && !status.ready && !status.oldApp
  watch(
    [
      () => state.value && [updateText(state.value), oldAppOf(state.value)].join(' ').trim(),
      // Also when the user asks while an automatic check is running.
      () => byHand.value && state.value?.status.type === 'checking',
    ],
    ([now], [before]) => {
      const type = state.value!.status.type
      const heard = byHand.value || !QUIET.includes(type)
      if (now && before && heard && !fromEarlierRun(state.value!)) news.value = now
      if (!STEPS.includes(type)) byHand.value = false
    },
  )
  let restarting = false
  let stops: (() => void)[] = []
  onScopeDispose(() => stops.forEach((stop) => stop()))

  function changed(now: UpdateState) {
    state.value = now
    if (now.updatedTo)
      ui.toast(`Sortwren was updated to ${now.updatedTo}`, {
        ms: 9000,
        action: { label: 'Release notes', run: openPage },
      })
  }

  /** Comes before the mail is opened, or the news that Sortwren was updated would be missed. */
  async function listen(asked: () => void) {
    const api = useBackend()
    try {
      stops = await Promise.all([api.on('update-state', changed), api.on('update-asked', asked)])
      const first = await api.updateState()
      // Something newer may have arrived meanwhile.
      state.value ??= first
    } catch (error) {
      ui.reportError(error)
    }
  }

  function check() {
    byHand.value = true
    useBackend().checkForUpdate().catch(ui.reportError)
  }
  const openPage = () => void useBackend().openUpdatePage().catch(ui.reportError)
  const cancelRestart = () => void useBackend().cancelRestart().catch(ui.reportError)

  /** Takes no more input. The answer gives it back, with the focus where it was. */
  async function block() {
    const held = document.activeElement
    // Ends a character that is being composed, and an address field takes in what is complete.
    if (held instanceof HTMLElement) held.blur()
    ui.blocked = true
    await nextTick()
    return async () => {
      ui.blocked = false
      await nextTick()
      if (held !== document.body) restoreFocus(held)
    }
  }

  /** Why nothing may be installed now, or null once all that was written is saved. */
  function saved() {
    let timer: ReturnType<typeof setTimeout> | undefined
    const late = new Promise<string>((done) => {
      timer = setTimeout(done, SAVE_LIMIT, 'saving took too long')
    })
    return Promise.race([compose.settle(), late]).finally(() => clearTimeout(timer))
  }

  /**
   * True to start over, as a message came late. False when the restart is over. When it works,
   * there is no answer, as Sortwren then ends.
   */
  async function install() {
    const unblock = await block()
    let reason: string | null
    try {
      reason = await saved()
      if (!reason) return (await useBackend().restartToUpdate(true)) === 'again'
    } finally {
      await unblock()
    }
    ui.toast(`Sortwren did not restart, because ${reason}.`, { tone: 'error' })
    cancelRestart()
    return false
  }

  async function restart() {
    if (restarting) return
    restarting = true
    try {
      while ((await useBackend().restartToUpdate(false)) === 'save' && (await install()));
    } catch (error) {
      const { code, message } = toAppError(error)
      // Says what has to be done before Sortwren ends, or it would not open again.
      const ms = code === 'update_not_put_back' ? Infinity : undefined
      ui.toast(message, { tone: 'error', ms })
    } finally {
      restarting = false
    }
  }

  return { state, line, news, shown, canCheck, listen, check, openPage, restart, cancelRestart }
})
