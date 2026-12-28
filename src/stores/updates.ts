import { defineStore } from 'pinia'
import { computed, onScopeDispose, shallowRef } from 'vue'
import { useBackend } from '@/lib/api'
import type { UpdateState } from '@/lib/types'
import { useUi } from './ui'

/** Newer versions of Sortwren. All of it works without an open mailbox. */
export const useUpdates = defineStore('updates', () => {
  const ui = useUi()
  const state = shallowRef<UpdateState>()
  /** False in a build that nobody updates, which then has nothing to show. */
  const shown = computed(() => !!state.value && state.value.place !== 'none')
  /** A store does this itself. */
  const canCheck = computed(() => ['mac', 'deb'].includes(state.value?.place ?? ''))
  let restarting = false
  let stops: (() => void)[] = []
  onScopeDispose(() => stops.forEach((stop) => stop()))

  /** Comes before the mail is opened, or the news that Sortwren was updated would be missed. */
  async function listen(asked: () => void) {
    const api = useBackend()
    try {
      stops = await Promise.all([
        api.on('update-state', (now) => (state.value = now)),
        api.on('update-asked', asked),
      ])
      const first = await api.updateState()
      // Something newer may have arrived meanwhile.
      state.value ??= first
    } catch (error) {
      ui.reportError(error)
    }
  }

  const check = () => void useBackend().checkForUpdate().catch(ui.reportError)
  const openPage = () => void useBackend().openUpdatePage().catch(ui.reportError)
  const cancelRestart = () => void useBackend().cancelRestart().catch(ui.reportError)

  async function restart() {
    if (restarting) return
    restarting = true
    const api = useBackend()
    try {
      while ((await api.restartToUpdate(false)) === 'save') {
        // No answer when it works, as Sortwren then ends. Otherwise a message came late.
        if ((await api.restartToUpdate(true)) !== 'again') break
      }
    } catch (error) {
      ui.reportError(error)
    } finally {
      restarting = false
    }
  }

  return { state, shown, canCheck, listen, check, openPage, restart, cancelRestart }
})
