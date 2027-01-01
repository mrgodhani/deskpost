<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { AGENT_LOG_PAGE, toAppError, useBackend } from '@/lib/api'
import type { AgentLogEntry } from '@/lib/types'
import { useAgents } from '@/stores/agents'
import { useUi } from '@/stores/ui'
import Btn from '../ui/Btn.vue'
import Modal from '../ui/Modal.vue'
import { listed, LISTED, outcome, UNDO_HOURS, type Listed, type Settled } from './agents/log'
import LogRow from './agents/LogRow.vue'
import Fold from './Fold.vue'
import Section from './Section.vue'

/**
 * What agents did, newest first. Asking for the first page is the person's look at the list: a
 * limit that waits for it is let go by it. So the page is asked for when the list comes into view,
 * and while an agent waits for that look, only when the person asks for it.
 */
const props = defineProps<{
  /** The time, so that Undo ends when a change is a day old. */
  now: number
  /** Counts up each time the app says that an agent's call was answered. */
  activity: number
  /** An agent's changes are stopped until the person looks at the list. */
  awaited: boolean
}>()
const emit = defineEmits<{
  /** The app was asked for the first page, which it counts as a look at the list. */
  looked: []
}>()

const ANCHOR = 'what-agents-did'
const ui = useUi()
const known = useAgents()
const section = ref<InstanceType<typeof Section>>()
const list = ref<HTMLElement>()
const start = ref<InstanceType<typeof Btn>>()
const olderButton = ref<InstanceType<typeof Btn>>()
/** Whether the list was asked for yet. */
const seen = ref(false)
/** `null` until the first page is there. */
const entries = ref<AgentLogEntry[] | null>(null)
const more = ref(false)
/** Why nothing is shown, in words. */
const problem = ref('')
/** Shown only when loading takes long: a word that flashes says nothing. */
const slow = ref(false)
const older = ref(false)
/** Agents did something since the list was loaded. It is not moved under the pointer. */
const stale = ref(false)
const open = ref<number | null>(null)
/** The call whose Undo is being asked for. */
const undoing = ref<number | null>(null)
/** How Undo went where the list does not say it itself, by the call. */
const settled = ref<Record<number, Settled>>({})
const clearing = ref(false)
const busy = ref(false)
/** Read out, as the words appear where the focus is not. */
const said = ref('')
let watching: IntersectionObserver | undefined
let gone = false
let asked = 0

/**
 * A call that touched several accounts has several entries, and a page can end between them. The
 * last row is then shown with the next page, so that no row is half of what a call did.
 */
const rows = computed<Listed[]>(() => {
  const all = listed(entries.value ?? [])
  return more.value ? all.slice(0, -1) : all
})
/** Whether any row is a change: then room for Undo is kept beside all of them. */
const aligned = computed(() => rows.value.some(({ first }) => first.tool === 'change'))

/**
 * The app has counted a look at the list. The page asks again what holds. When the person has left
 * it meanwhile, nothing hears this, and the line in the sidebar still has to go.
 */
function looked() {
  if (gone) void known.load().catch(() => {})
  else emit('looked')
}

/** Reads the list from the top, as far as it was shown. The first page is a look at the list. */
async function read(count: number) {
  const mine = ++asked
  const api = useBackend()
  const all: AgentLogEntry[] = []
  let full = true
  while (full && all.length < Math.max(count, 1)) {
    const page = await api.agentLog(all.at(-1)?.id ?? null)
    if (!all.length) looked()
    if (gone || mine !== asked) return false
    all.push(...page)
    full = page.length === AGENT_LOG_PAGE
  }
  entries.value = all
  more.value = full
  stale.value = false
  if (!listed(all).some(({ call }) => call === open.value)) open.value = null
  return true
}

async function first() {
  problem.value = ''
  slow.value = false
  const waited = setTimeout(() => (slow.value = true), 1000)
  try {
    await read(entries.value?.length ?? 0)
  } catch (error) {
    if (!gone) problem.value = toAppError(error).message
  } finally {
    clearTimeout(waited)
  }
}

/** After something changed. The list stays as it is when the answer does not come. */
const again = () => read(entries.value?.length ?? 0).catch(ui.reportError)

/** Whether the focus is where a control left it: on nothing, or still within `el`. */
const adrift = (el: Element | null | undefined) => {
  const at = document.activeElement
  return !at || at === document.body || !!el?.contains(at)
}

async function showOlder() {
  const before = entries.value?.at(-1)?.id
  if (older.value || before === undefined) return
  const button = olderButton.value?.$el as HTMLElement | undefined
  // The button takes no input while it waits, and a browser then takes the focus from it.
  const mine = !!button && document.activeElement === button
  const shown = rows.value.length
  older.value = true
  const call = ++asked
  try {
    const page = await useBackend().agentLog(before)
    if (gone || call !== asked) return
    entries.value = [...(entries.value ?? []), ...page]
    more.value = page.length === AGENT_LOG_PAGE
  } catch (error) {
    ui.reportError(error)
  } finally {
    older.value = false
    await nextTick()
    // On to the first of the older rows, as the button may be gone. Back to it when none came.
    if (!gone && mine && adrift(button)) {
      const next = list.value?.querySelectorAll<HTMLElement>(':scope > li > button')[shown]
      ;(next ?? (olderButton.value?.$el as HTMLElement | undefined) ?? heading())?.focus()
    }
  }
}

const rowOf = (call: number) => list.value?.querySelector<HTMLElement>(`[data-call="${call}"]`)
const toggleOf = (call: number) => rowOf(call)?.querySelector<HTMLElement>('button')

/**
 * The person's own Undo of what an agent changed. It says how it went in the row and raises no
 * toast, and it is not what Z takes back.
 */
async function undo(row: Listed) {
  if (undoing.value !== null) return
  // The button takes no input while it waits, and a browser then takes the focus from it.
  const mine = adrift(rowOf(row.call))
  undoing.value = row.call
  try {
    const answer = await useBackend().undoAgentChange(row.call)
    const how: Settled = answer.type === 'undone' ? { ...answer, by: null } : answer
    settled.value = { ...settled.value, [row.call]: how }
    await again()
    // The same words twice in a row would be read out once.
    said.value = ''
    await nextTick()
    said.value = `${outcome(how)}.`
  } catch (error) {
    ui.reportError(error)
    await again()
  } finally {
    undoing.value = null
    await nextTick()
    // Not when the person has gone on to something else meanwhile.
    if (!gone && mine && adrift(rowOf(row.call))) {
      // Undo is gone when it went well: the row it belongs to takes the focus. When it failed,
      // Undo is offered again and takes it back.
      const again = settled.value[row.call] ? null : rowOf(row.call)?.querySelector('[data-undo]')
      ;((again as HTMLElement | null) ?? toggleOf(row.call) ?? heading())?.focus()
    }
  }
}

async function clear() {
  busy.value = true
  try {
    await useBackend().clearAgentLog()
    asked++
    // An empty list ends the wait for a review, so the page asks again what holds.
    looked()
    entries.value = []
    more.value = false
    stale.value = false
    open.value = null
    settled.value = {}
    clearing.value = false
    said.value = 'The list is cleared.'
    await nextTick()
    heading()?.focus()
  } catch (error) {
    ui.reportError(error)
  } finally {
    busy.value = false
  }
}

const heading = () => (section.value?.$el as HTMLElement | undefined)?.querySelector('h2')
/** Coming into view, or the Tab key passing by. Neither is a look while an agent waits for one. */
const pass = () => props.awaited || see()

// Not before the person has seen the list, and not while it is on its way.
watch(
  () => props.activity,
  () => {
    if (entries.value) stale.value = true
  },
)

/**
 * The list has come into view, or was asked for. Until then a button stands in its place, so that
 * Tab leads to the list as well: the keys reach nothing in a part of the page that is empty.
 */
async function see() {
  if (seen.value) return
  const focused = document.activeElement === start.value?.$el
  seen.value = true
  watching?.disconnect()
  void first()
  if (!focused) return
  await nextTick()
  heading()?.focus()
}

/**
 * "Review" in the mail window leads here: the list is asked for, and its heading is at the top
 * with the focus, so that Tab goes on into the list.
 */
async function land() {
  if (ui.anchor !== ANCHOR) return
  ui.anchor = null
  void see()
  await nextTick()
  const to = heading()
  // Only the page of settings moves: `scrollIntoView` would move the window under it as well.
  const pane = to?.closest('main')
  if (to && pane) {
    const above = to.getBoundingClientRect().top - pane.getBoundingClientRect().top
    pane.scrollTo({ top: pane.scrollTop + above - 24 })
  }
  to?.focus({ preventScroll: true })
}
watch(() => ui.anchor, land)

onMounted(() => {
  if (typeof IntersectionObserver !== 'undefined') {
    watching = new IntersectionObserver((entries) => {
      if (entries.some((entry) => entry.isIntersecting)) void pass()
    })
    watching.observe(section.value?.$el as HTMLElement)
  } else void pass()
  void land()
})
onBeforeUnmount(() => {
  gone = true
  watching?.disconnect()
})
</script>

<template>
  <Section
    ref="section"
    :anchor="ANCHOR"
    title="What agents did"
    :note="`Every search, read, change and draft of an agent, and most calls that Deskpost refused it. The list is stored only on this computer. A change can be undone for ${UNDO_HOURS} hours, as far as the mail has not changed since.`"
  >
    <template #action
      ><Btn v-if="entries?.length" @click="clearing = true">Clear list</Btn></template
    >
    <p class="sr-only" role="status">{{ said }}</p>
    <Fold class="mb-3" title="About this list">
      <p class="max-w-[68ch] text-ink-2">
        Some refused calls leave no entry: one from a paused agent, one with a wrong key, and one
        that asks for its accounts or categories. The list keeps about
        {{ LISTED.toLocaleString() }} entries, and older ones drop out. You can clear it, and
        removing an account removes its entries.
      </p>
    </Fold>
    <Btn v-if="!seen" ref="start" @click="see" @focus="pass">Show the list</Btn>
    <div v-else-if="problem">
      <p class="max-w-[68ch] text-ink-2" role="alert">
        What agents did could not be loaded. {{ problem }}
      </p>
      <Btn class="mt-3" @click="first">Try again</Btn>
    </div>
    <p v-else-if="!entries" class="text-ink-3" role="status">
      {{ slow ? 'Loading the list' : '' }}
    </p>
    <template v-else>
      <!-- Also over an empty list: one that was loaded empty or cleared can have filled since. -->
      <p v-if="stale" class="mb-3 flex flex-wrap items-center gap-x-3 gap-y-1 text-ink-2">
        Agents have done more since this list was loaded.
        <button
          type="button"
          class="rounded py-0.5 font-medium text-ink underline underline-offset-2 hover:bg-hover"
          @click="again"
        >
          Show what is new
        </button>
      </p>
      <p v-if="!entries.length" class="border-y border-line py-3 text-ink-3">Nothing is listed.</p>
      <ul v-else ref="list" class="border-t border-line">
        <LogRow
          v-for="row in rows"
          :key="row.call"
          :row="row"
          :open="open === row.call"
          :now="now"
          :settled="settled[row.call] ?? null"
          :undoing="undoing === row.call"
          :aligned="aligned"
          @toggle="open = open === row.call ? null : row.call"
          @undo="undo(row)"
        />
      </ul>
      <Btn v-if="more" ref="olderButton" class="mt-3" :loading="older" @click="showOlder"
        >Show older</Btn
      >
    </template>

    <Modal
      v-if="clearing"
      title="Clear the list of what agents did?"
      :busy="busy"
      @close="clearing = false"
    >
      <div class="space-y-3 px-5 pt-2 text-ink-2">
        <p>
          This removes every entry, for all agents. It undoes nothing, and no change in the list can
          be undone afterwards.
        </p>
        <p>Your mail stays as it is, and so does what each agent may do.</p>
      </div>
      <div class="flex flex-wrap justify-end gap-2 p-5">
        <Btn :disabled="busy" @click="clearing = false">Keep the list</Btn
        ><Btn variant="danger" :loading="busy" @click="clear">Clear list</Btn>
      </div>
    </Modal>
  </Section>
</template>
