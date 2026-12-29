import { defineStore } from 'pinia'
import { computed, ref, shallowRef, watch } from 'vue'
import { useBackend } from '@/lib/api'
import type { AgentNews, AgentsState } from '@/lib/types'

const conversations = (count: number) =>
  `${count.toLocaleString()} conversation${count === 1 ? '' : 's'}`

/** "Claude Code read 14 and changed 12 conversations". Nothing when no agent read or changed any. */
export function newsText({ agents, name, read, changed }: AgentNews): string {
  if (!read && !changed) return ''
  const who = agents === 1 && name ? name : `${agents.toLocaleString()} agents`
  if (!changed) return `${who} read ${conversations(read)}`
  if (!read) return `${who} changed ${conversations(changed)}`
  return `${who} read ${read.toLocaleString()} and changed ${conversations(changed)}`
}

/** What the mail window says while every agent waits for the list to be opened. */
export const STOPPED = 'Agents are stopped until you review what they did'

/** What the mail window knows of agents: whether they may connect, and what they did. */
export const useAgents = defineStore('agents', () => {
  const state = shallowRef<AgentsState | null>(null)
  /** What agents did since the person last opened the list of it. Empty when that is nothing. */
  const line = computed(() => (state.value ? newsText(state.value.news) : ''))
  /**
   * Every agent waits for the person to open the list: it holds more new entries than it keeps.
   * Those can be searches, drafts and refusals, of which `line` says nothing.
   */
  const stopped = computed(() => (state.value?.waitForReview ? STOPPED : ''))
  /**
   * Read out once, when the line appears. Its count then goes up without a word. The stop is
   * read out when it begins, also beside a line that stands already.
   */
  const said = ref('')
  watch([stopped, line], ([stop, now], [stopBefore, was]) => {
    if (stop !== stopBefore) said.value = stop || now
    else if (!stop && (!now || !was)) said.value = now
  })
  let asking: Promise<void> | null = null
  let again = false

  /** One question at a time: an agent at work is answered many times a second. */
  function load(): Promise<void> {
    if (asking) {
      again = true
      return asking
    }
    asking = (async () => {
      try {
        do {
          again = false
          state.value = await useBackend().agentsState()
        } while (again)
      } finally {
        asking = null
      }
    })()
    return asking
  }

  return { state, line, stopped, said, load }
})
