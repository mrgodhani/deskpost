import { defineStore } from 'pinia'
import { ref, shallowRef, watch } from 'vue'
import { useBackend } from '@/lib/api'
import { useMail } from './mail'
import { useUi } from './ui'

/**
 * Leaving a mailing list. Kept apart from the reading pane, which goes while Settings are open: a
 * sender can take 30 seconds to answer, and nothing waits for that.
 */
export const useUnsubscribe = defineStore('unsubscribe', () => {
  const mail = useMail()
  const ui = useUi()
  /** What the dialog asks about. Fixed when it opens. */
  const about = shallowRef<{ thread: number; message: number; sender: string } | null>(null)
  /** The messages whose request has gone out and has no answer yet. */
  const asked = ref(new Set<number>())

  function ask() {
    const message = mail.detail?.messages.findLast((m) => m.canUnsubscribe)
    if (!mail.detail || !message) return
    about.value = {
      thread: mail.detail.summary.id,
      message: message.id,
      sender: message.from.email,
    }
  }

  async function send(message: number) {
    if (asked.value.has(message)) return
    asked.value.add(message)
    try {
      const outcome = await useBackend().unsubscribe(message)
      ui.toast(
        {
          done: 'The sender accepted your request to unsubscribe',
          opened: 'Finish unsubscribing in the page that opened',
          draft: 'Send this message to unsubscribe',
        }[outcome],
      )
    } catch (error) {
      ui.reportError(error)
    } finally {
      asked.value.delete(message)
      if (about.value?.message === message) about.value = null
    }
  }

  // Without its message the dialog has nothing left to ask, unless the request has gone out.
  watch([() => mail.detail, () => mail.detailError], ([detail, problem]) => {
    const at = about.value
    if (!at || at.thread !== mail.openId || asked.value.has(at.message)) return
    if (detail ? detail.messages.some((m) => m.id === at.message) : !problem) return
    about.value = null
    ui.toast(problem ?? 'That message no longer exists')
  })

  return { about, asked, ask, send }
})
