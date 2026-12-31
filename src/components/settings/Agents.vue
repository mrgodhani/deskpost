<script setup lang="ts">
import { Info, Plus, X } from '@lucide/vue'
import { nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import { toAppError, useBackend } from '@/lib/api'
import type { AgentsState, AgentStatus } from '@/lib/types'
import { useAgents } from '@/stores/agents'
import { useUi } from '@/stores/ui'
import Btn from '../ui/Btn.vue'
import Modal from '../ui/Modal.vue'
import Switch from '../ui/Switch.vue'
import AgentLog from './AgentLog.vue'
import AgentRow from './agents/AgentRow.vue'
import NewAgent from './agents/NewAgent.vue'
import Row from './Row.vue'
import Section from './Section.vue'

/**
 * What stays impossible whatever an agent asks and whatever level it has. These are constants of
 * the app (rule 9 in docs/architecture.md), not settings.
 */
const NEVER = [
  'Send mail, or schedule it',
  'Delete mail for good',
  'Unsubscribe, load remote images or open links',
  'Read or change mail in Junk',
  'Read what is in attachments, or attach files',
  'Set Bcc, or choose who a reply goes to',
  'Change categories, rules, accounts or settings',
  'Read your passwords or keys',
  'Reach an account before you agree to it',
]

const ui = useUi()
/** What the mail window says of agents. It is told what this page learns. */
const known = useAgents()
const state = ref<AgentsState | null>(null)
const agents = ref<AgentStatus[]>([])
/** Why nothing is shown, in words. */
const problem = ref('')
/** Shown only when loading takes long: a word that flashes says nothing. */
const slow = ref(false)
const turningOn = ref(false)
const busy = ref(false)
const adding = ref(false)
const open = ref<number | null>(null)
const contacted = ref<number[]>([])
const now = ref(Date.now())
/** How often the app said that an agent's call was answered, for the list of what agents did. */
const activity = ref(0)
const addButton = ref<InstanceType<typeof Btn>>()
const list = ref<HTMLElement>()
let stops: (() => void)[] = []
let gone = false
let ticking: ReturnType<typeof setInterval> | undefined

let asking: Promise<void> | null = null
let again = false

async function ask() {
  const api = useBackend()
  const [nextState, nextAgents] = await Promise.all([api.agentsState(), api.agents()])
  if (gone) return
  state.value = nextState
  known.state = nextState
  agents.value = nextAgents
  now.value = Date.now()
  if (!nextAgents.some((agent) => agent.id === open.value)) open.value = null
}

/**
 * One question at a time, and one more afterwards for all that happened meanwhile. The app
 * answers in any order, so two questions at once could leave the older answer on the page, and an
 * agent at work is answered many times a second.
 */
function load(): Promise<void> {
  if (asking) {
    again = true
    return asking
  }
  asking = (async () => {
    try {
      do {
        again = false
        await ask()
      } while (again && !gone)
    } finally {
      asking = null
    }
  })()
  return asking
}

/** After something changed. The page stays as it is when the answer does not come. */
const refresh = () => load().catch(ui.reportError)

async function first() {
  problem.value = ''
  slow.value = false
  const waited = setTimeout(() => (slow.value = true), 1000)
  try {
    await load()
  } catch (error) {
    problem.value = toAppError(error).message
  } finally {
    clearTimeout(waited)
  }
}

onMounted(async () => {
  ticking = setInterval(() => {
    const was = now.value
    now.value = Date.now()
    // A pause by the limit has ended: the app says what holds now.
    const ended = agents.value.some(
      ({ changesStopped: stop }) => stop?.type === 'until' && stop.at > was && stop.at <= now.value,
    )
    if (ended) void refresh()
  }, 15_000)
  const api = useBackend()
  const listening = await Promise.all([
    api.on('agents-changed', () => void refresh()),
    api.on('agent-activity', () => {
      activity.value++
      void refresh()
    }),
    api.on('agent-contact', (id) => {
      contacted.value = [...contacted.value, id]
      void refresh()
    }),
  ])
  if (gone) listening.forEach((stop) => stop())
  else stops = listening
  await first()
})
onBeforeUnmount(() => {
  gone = true
  clearInterval(ticking)
  stops.forEach((stop) => stop())
})

async function allow(on: boolean) {
  busy.value = true
  try {
    await useBackend().allowAgents(on)
    turningOn.value = false
    if (!on) adding.value = false
  } catch (error) {
    ui.reportError(error)
  } finally {
    busy.value = false
    await refresh()
  }
}
const keepOff = () => {
  if (!busy.value) turningOn.value = false
}

const focusAdd = () => (addButton.value?.$el ?? document.querySelector('main'))?.focus()

async function closeAdding(id: number | null) {
  adding.value = false
  if (id !== null && agents.value.some((agent) => agent.id === id)) open.value = id
  await nextTick()
  if (open.value === id && id !== null)
    list.value?.querySelector<HTMLElement>(`[data-agent="${id}"] button`)?.focus()
  else focusAdd()
}

async function removed() {
  await refresh()
  await nextTick()
  focusAdd()
}
</script>

<template>
  <div v-if="problem">
    <p class="max-w-[68ch] text-ink-2" role="alert">
      Agent access could not be loaded. {{ problem }}
    </p>
    <Btn class="mt-3" @click="first">Try again</Btn>
  </div>
  <p v-else-if="!state" class="text-ink-3" role="status">
    {{ slow ? 'Loading agent access' : '' }}
  </p>
  <Section v-else-if="!state.offered" title="Agent access">
    <p class="border-y border-line py-3 text-ink-3">
      Agent access is not available in this version of Sortwren yet. The Mac app and the .deb
      package for Linux have it.
    </p>
  </Section>
  <template v-else>
    <Section
      title="Agent access"
      note="An agent is an AI program on this computer that works for you, such as Claude Code, Codex or Cursor. With access it can search, read and organise your mail and write drafts. Mail that an agent reads goes to the company behind the agent, under that company’s terms. Sortwren cannot see where it goes."
    >
      <Row
        label="Allow agents to connect"
        :note="
          !state.allowed
            ? 'Off. Nothing waits for agents, and none can connect.'
            : state.listening
              ? 'While Sortwren is open, it waits for agents on this computer.'
              : undefined
        "
      >
        <Switch
          label="Allow agents to connect"
          :disabled="busy"
          :model-value="state.allowed"
          @update:model-value="$event ? (turningOn = true) : allow(false)"
        />
      </Row>
      <p v-if="state.allowed && !state.listening" class="mt-3 max-w-[68ch] text-warn">
        Sortwren is not waiting for agents right now, so none can connect.
        {{ state.notListening }}
      </p>
      <h3 class="mt-4 font-medium">What no agent can do</h3>
      <ul class="mt-1.5 columns-2 gap-x-8 text-ink-2 max-lg:columns-1">
        <li v-for="line in NEVER" :key="line" class="mb-1.5 flex break-inside-avoid gap-2">
          <X class="mt-0.75 size-4 shrink-0 text-ink-3" aria-hidden="true" />{{ line }}
        </li>
      </ul>
      <ul class="mt-4 max-w-[68ch] space-y-1.5 text-ink-2">
        <li class="flex gap-2">
          <Info class="mt-0.75 size-4 shrink-0 text-ink-3" aria-hidden="true" />Sortwren also holds
          back sign-in mail and replaces card numbers and the like where it recognises them. It can
          miss some, and there is no preview.
        </li>
        <li class="flex gap-2">
          <Info class="mt-0.75 size-4 shrink-0 text-ink-3" aria-hidden="true" />What Sortwren cannot
          control: what an agent’s company does with the mail it reads.
        </li>
      </ul>
      <p v-if="state.refused" class="mt-4 text-ink-3">
        {{
          state.refused === 1
            ? '1 connection was'
            : `${state.refused.toLocaleString()} connections were`
        }}
        refused since Sortwren started: no valid key.
      </p>
    </Section>

    <Section
      title="Your agents"
      :note="
        !state.helper
          ? undefined
          : !state.allowed && agents.length
            ? 'Agent access is off, so none of these can connect. Their access is kept.'
            : undefined
      "
    >
      <template #action
        ><Btn v-if="state.allowed && state.helper && !adding" ref="addButton" @click="adding = true"
          ><Plus aria-hidden="true" />Add an agent</Btn
        ></template
      >
      <p v-if="!state.helper" class="mb-3 max-w-[68ch] text-warn">
        Sortwren cannot find its helper program, sortwren-mcp, beside the app, so it has no command
        to give an agent. Install Sortwren again to add an agent or make a new key.
      </p>
      <NewAgent
        v-if="adding && state.helper"
        :class="agents.length && 'border-b-0'"
        :helper="state.helper"
        :agents="agents"
        :contacted="contacted"
        @added="refresh"
        @close="closeAdding"
      />
      <ul v-if="agents.length" ref="list" class="border-t border-line">
        <AgentRow
          v-for="agent in agents"
          :key="agent.id"
          :data-agent="agent.id"
          :agent="agent"
          :open="open === agent.id"
          :helper="state.helper"
          :now="now"
          @toggle="open = open === agent.id ? null : agent.id"
          @changed="refresh"
          @removed="removed"
        />
      </ul>
      <p v-else-if="!adding" class="border-y border-line py-3 text-ink-3">
        {{
          state.allowed
            ? 'No agents yet. Add one to choose what it may do.'
            : 'No agents yet. Turn on “Allow agents to connect” to add one.'
        }}
      </p>
    </Section>

    <AgentLog
      :now="now"
      :activity="activity"
      :awaited="agents.some((agent) => agent.changesStopped?.type === 'review')"
      @looked="refresh"
    />

    <Modal
      v-if="turningOn"
      title="Let AI agents on this computer connect to Sortwren?"
      @close="keepOff"
    >
      <div class="space-y-3 px-5 pt-2 text-ink-2">
        <p>
          Sortwren then waits for agents on this computer. No agent can read anything until you add
          it and give it access to an account.
        </p>
        <p>You can turn this off here at any time. That ends every connection at once.</p>
      </div>
      <div class="flex flex-wrap justify-end gap-2 p-5">
        <Btn :disabled="busy" @click="keepOff">Keep it off</Btn
        ><Btn variant="primary" :loading="busy" @click="allow(true)">Allow agents</Btn>
      </div>
    </Modal>
  </template>
</template>
