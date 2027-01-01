<script setup lang="ts">
import { Info, Plus, X } from '@lucide/vue'
import { computed, nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import { toAppError, useBackend } from '@/lib/api'
import { oneAtATime } from '@/lib/questions'
import type { AgentStatus } from '@/lib/types'
import { useAgents } from '@/stores/agents'
import { useUi } from '@/stores/ui'
import Btn from '../ui/Btn.vue'
import Modal from '../ui/Modal.vue'
import Switch from '../ui/Switch.vue'
import AgentLog from './AgentLog.vue'
import Fold from './Fold.vue'
import AgentRow from './agents/AgentRow.vue'
import NewAgent from './agents/NewAgent.vue'
import Row from './Row.vue'
import Section from './Section.vue'

/**
 * What stays impossible whatever an agent asks and whatever level it has. These are constants of
 * the app (rule 11 in docs/architecture.md), not settings.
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
const known = useAgents()
/** Whether this page has its first answers. What the window knew before can be old. */
const loaded = ref(false)
const state = computed(() => (loaded.value ? known.state : null))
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

const loadList = oneAtATime(async () => {
  if (gone) return
  const next = await useBackend().agents()
  if (gone) return
  agents.value = next
  now.value = Date.now()
  if (!next.some((agent) => agent.id === open.value)) open.value = null
})
const load = () => Promise.all([known.load(), loadList()])

/** After something changed. The page stays as it is when the answer does not come. */
const refresh = () => load().catch(ui.reportError)

async function first() {
  problem.value = ''
  slow.value = false
  const waited = setTimeout(() => (slow.value = true), 1000)
  try {
    await load()
    loaded.value = true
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
      // The window asks for the rest itself, for the line in the sidebar.
      void loadList().catch(ui.reportError)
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
      Agent access is not available in this version of Deskpost yet. The Mac app and the .deb
      package for Linux have it.
    </p>
  </Section>
  <template v-else>
    <Section
      title="Agent access"
      note="With access, an AI agent on this computer, such as Claude Code or Codex, can search, read and organise your mail and write drafts. Mail that an agent reads goes to the company behind the agent, under that company’s terms. Deskpost cannot see where it goes."
    >
      <Row
        label="Allow agents to connect"
        :note="
          !state.allowed
            ? 'Off. No agent can connect.'
            : state.listening
              ? 'Agents can connect while Deskpost is open.'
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
        Deskpost is not waiting for agents right now, so none can connect.
        {{ state.notListening }}
      </p>
      <!-- Open while it helps to decide. After that the person's own agents come first. -->
      <Fold
        :key="String(state.allowed)"
        class="mt-4"
        title="What no agent can do"
        :start-open="!state.allowed"
      >
        <ul class="columns-2 gap-x-8 text-ink-2 max-lg:columns-1">
          <li v-for="line in NEVER" :key="line" class="mb-1.5 flex break-inside-avoid gap-2">
            <X class="mt-0.75 size-4 shrink-0 text-ink-3" aria-hidden="true" />{{ line }}
          </li>
        </ul>
      </Fold>
      <p class="mt-3 flex max-w-[68ch] gap-2 text-ink-2">
        <Info class="mt-0.75 size-4 shrink-0 text-ink-3" aria-hidden="true" />Deskpost also holds
        back sign-in mail and replaces card numbers and the like where it recognises them. It can
        miss some, and there is no preview.
      </p>
      <p v-if="state.refused" class="mt-4 text-ink-3">
        {{
          state.refused === 1
            ? '1 connection was'
            : `${state.refused.toLocaleString()} connections were`
        }}
        refused since Deskpost started: no valid key.
      </p>
    </Section>

    <Section
      title="Your agents"
      :note="
        !state.helper
          ? undefined
          : !state.allowed && agents.length
            ? 'Their access is kept while agent access is off.'
            : undefined
      "
    >
      <template #action
        ><Btn v-if="state.allowed && state.helper && !adding" ref="addButton" @click="adding = true"
          ><Plus aria-hidden="true" />Add an agent</Btn
        ></template
      >
      <p v-if="!state.helper" class="mb-3 max-w-[68ch] text-warn">
        Deskpost cannot find its helper program, deskpost-mcp. Install Deskpost again to add an
        agent or make a new key.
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
      title="Let AI agents on this computer connect to Deskpost?"
      :busy="busy"
      @close="turningOn = false"
    >
      <div class="space-y-3 px-5 pt-2 text-ink-2">
        <p>
          Deskpost then waits for agents on this computer. No agent can read anything until you add
          it and give it access to an account.
        </p>
        <p>You can turn this off here at any time. That ends every connection at once.</p>
      </div>
      <div class="flex flex-wrap justify-end gap-2 p-5">
        <Btn :disabled="busy" @click="turningOn = false">Keep it off</Btn
        ><Btn variant="primary" :loading="busy" @click="allow(true)">Allow agents</Btn>
      </div>
    </Modal>
  </template>
</template>
