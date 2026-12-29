<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, useId } from 'vue'
import { toAppError, useBackend } from '@/lib/api'
import type { AddedAgent, AgentStatus } from '@/lib/types'
import Btn from '../../ui/Btn.vue'
import Step from '../add/Step.vue'
import Command from './Command.vue'
import { isBlock, KINDS, type AgentKind } from './command'

/** Adding an agent, in place: name it, run its command, and see it reach Sortwren. */
const props = defineProps<{
  helper: string
  agents: AgentStatus[]
  /** The agents the app has heard from for the first time while this page was open. */
  contacted: number[]
}>()
const emit = defineEmits<{
  /** The agent exists, so the list has one more. */
  added: []
  /** Closed, with the agent that was made, if one was. */
  close: [id: number | null]
}>()

/** How long the page waits before it says what to try. */
const PATIENCE = 2 * 60_000
const id = useId()
const kind = ref<AgentKind>('claude')
const name = ref(KINDS[0]!.name)
/** Until the person types a name, it follows the agent they chose. */
const named = ref(false)
const busy = ref(false)
const problem = ref('')
const made = ref<AddedAgent | null>(null)
const late = ref(false)
const kindField = ref<HTMLSelectElement>()
const nameField = ref<HTMLInputElement>()
const second = ref<HTMLElement>()
let waiting: ReturnType<typeof setTimeout> | undefined

onMounted(() => kindField.value?.focus())
onBeforeUnmount(() => clearTimeout(waiting))

function chose() {
  if (named.value) return
  name.value = kind.value === 'other' ? '' : KINDS.find((k) => k.id === kind.value)!.name
}

const reached = computed(() => {
  const agent = made.value?.agent
  if (!agent) return false
  const now = props.agents.find((known) => known.id === agent.id)
  return props.contacted.includes(agent.id) || !!now?.inUse || (now?.lastUsedAt ?? null) !== null
})

async function make() {
  busy.value = true
  problem.value = ''
  try {
    made.value = await useBackend().addAgent(name.value)
    emit('added')
    waiting = setTimeout(() => (late.value = true), PATIENCE)
    await nextTick()
    // A screen reader reads the heading of the step that is next.
    second.value?.focus()
  } catch (error) {
    problem.value = toAppError(error).message
    await nextTick()
    nameField.value?.focus()
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <form
    class="border-y border-line py-4"
    aria-label="Add an agent"
    @submit.prevent="made || make()"
  >
    <ol class="space-y-5">
      <Step :n="1">
        <h3 class="font-medium">Name the agent</h3>
        <p v-if="made" class="text-ink-2 [overflow-wrap:anywhere]">{{ made.agent.name }}</p>
        <template v-else>
          <div class="mt-2 flex max-w-xl flex-wrap gap-x-3 gap-y-3">
            <div class="w-44 max-w-full">
              <label :for="`${id}-kind`" class="mb-1 block font-medium">Agent</label>
              <select
                :id="`${id}-kind`"
                ref="kindField"
                v-model="kind"
                class="field"
                @change="chose"
              >
                <option v-for="k in KINDS" :key="k.id" :value="k.id">{{ k.name }}</option>
              </select>
            </div>
            <div class="min-w-48 flex-1">
              <label :for="`${id}-name`" class="mb-1 block font-medium">Name</label>
              <input
                :id="`${id}-name`"
                ref="nameField"
                v-model="name"
                class="field"
                autocomplete="off"
                spellcheck="false"
                maxlength="80"
                :placeholder="kind === 'other' ? 'What you call it' : undefined"
                :aria-invalid="!!problem"
                :aria-describedby="problem ? `${id}-problem` : `${id}-hint`"
                @input="named = true"
              />
            </div>
          </div>
          <p v-if="problem" :id="`${id}-problem`" class="mt-2 text-danger" role="alert">
            {{ problem }}
          </p>
          <p v-else :id="`${id}-hint`" class="mt-2 max-w-[62ch] text-ink-3">
            The name is how Sortwren lists what this agent did. A new agent has no access to any
            account.
          </p>
          <div class="mt-3 flex flex-wrap gap-2">
            <Btn type="submit" variant="primary" :loading="busy">Make the command</Btn>
            <Btn variant="ghost" :disabled="busy" @click="emit('close', null)">Cancel</Btn>
          </div>
        </template>
      </Step>
      <Step :n="2">
        <h3
          ref="second"
          tabindex="-1"
          class="rounded-sm font-medium"
          :class="!made && 'text-ink-3'"
        >
          {{ isBlock(kind) ? 'Add it to the agent’s settings' : 'Run the command in a terminal' }}
        </h3>
        <Command
          v-if="made"
          class="mt-1"
          :kind="kind"
          :helper="helper"
          :secret="made.key"
          :agent="made.agent.name"
        />
      </Step>
      <Step :n="3">
        <h3 class="font-medium" :class="!made && 'text-ink-3'">Start the agent</h3>
        <p v-if="made && !reached" class="mt-1 max-w-[68ch] text-ink-2">
          Start {{ made.agent.name }}, or start it again if it is running, and ask it which mail
          accounts it can use.
        </p>
        <!-- There from the start, so that what comes into it is read out. -->
        <div role="status" class="max-w-[68ch]" :class="made && 'mt-1'">
          <template v-if="reached">
            <p class="font-medium">The agent reached Sortwren</p>
            <p class="text-ink-2">
              It has no access to any account yet. Choose what it may do in its row below.
            </p>
          </template>
          <template v-else-if="made">
            <p class="font-medium">Waiting for the agent</p>
            <p v-if="late" class="mt-1 text-ink-2">
              Nothing from {{ made.agent.name }} yet.
              {{
                isBlock(kind)
                  ? 'Check that the block is in the file and the file is saved,'
                  : 'Check that the command ran without an error,'
              }}
              then start {{ made.agent.name }} again and ask it about your mail. Sortwren keeps
              listening. If the command is lost, make a new key in the agent’s row.
            </p>
          </template>
        </div>
        <Btn
          v-if="made"
          class="mt-3"
          :variant="reached ? 'primary' : 'secondary'"
          @click="emit('close', made.agent.id)"
          >{{ reached ? 'Done' : 'Close' }}</Btn
        >
      </Step>
    </ol>
  </form>
</template>
