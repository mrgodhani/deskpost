<script setup lang="ts">
import { ChevronDown } from '@lucide/vue'
import { computed, nextTick, ref, useId, watch } from 'vue'
import { useBackend } from '@/lib/api'
import { plural } from '@/lib/format'
import type { Account, AgentLevel, AgentStatus } from '@/lib/types'
import { useMail } from '@/stores/mail'
import { useUi } from '@/stores/ui'
import Btn from '../../ui/Btn.vue'
import Modal from '../../ui/Modal.vue'
import Switch from '../../ui/Switch.vue'
import Row from '../Row.vue'
import Command from './Command.vue'
import { kindOf, KINDS, type AgentKind } from './command'

/** One agent: what it may do in a line, and opened in place, the controls for it. */
const props = defineProps<{
  agent: AgentStatus
  open: boolean
  /** Where the helper is, for a new command. Without it there is none to show. */
  helper: string | null
  /** The time, so that "2 minutes ago" moves on. */
  now: number
}>()
const emit = defineEmits<{
  toggle: []
  /** Something of the agent changed in the app. */
  changed: []
  removed: []
}>()

/**
 * The limits as the app has them (`AGENT_LIMITS` in `crates/core`). A test holds these to the
 * numbers recorded from the app. `call` is the most conversations one change takes: the app says
 * that changes are held back from where a call of that size would pass a limit, since an agent is
 * refused there. So the words say "more than" what is left below the limit, which is true from
 * the first conversation at which the state shows.
 */
const MOST = { changes: 500, minutes: 10, beforeReview: 2000, listed: 10_000, call: 50 }
const LEVELS: { id: AgentLevel; label: string; means: string }[] = [
  { id: 'none', label: 'No access', means: 'Cannot see this account.' },
  { id: 'read', label: 'Read', means: 'Can search and read mail here. Cannot change anything.' },
  {
    id: 'organise',
    label: 'Read and organise',
    means: 'Can search, read and organise mail here. Cannot write drafts.',
  },
  {
    id: 'draft',
    label: 'Read, organise and draft',
    means: 'Can search, read and organise mail here, and write drafts. Only you send them.',
  },
]
const RANK: Record<AgentLevel, number> = { none: 0, read: 1, organise: 2, draft: 3 }

const mail = useMail()
const ui = useUi()
const id = useId()
/** The first access to an account waits here for the person's yes. */
const asking = ref<{ account: Account; level: AgentLevel } | null>(null)
const renewing = ref(false)
const removing = ref(false)
/** Only the work of the open dialog. Nothing else holds a dialog. */
const busy = ref(false)
/** A key that was just made. It is gone when the row closes. */
const fresh = ref<string | null>(null)
const kind = ref<AgentKind>('other')
const freshHeading = ref<HTMLElement>()

watch(
  () => props.open,
  (open) => {
    if (!open) fresh.value = null
  },
)

const levelIn = (accountId: string): AgentLevel =>
  props.agent.access.find((access) => access.accountId === accountId)?.level ?? 'none'
const agreed = (accountId: string) =>
  props.agent.access.some((access) => access.accountId === accountId)
const label = (level: AgentLevel) => LEVELS[RANK[level]]!.label

/** "Reads 2 accounts, organises 1": every level includes the ones before. */
const access = computed(() => {
  const ranks = mail.accounts.map((account) => RANK[levelIn(account.id)])
  const [reads, organises, drafts] = [1, 2, 3].map((at) => ranks.filter((r) => r >= at).length)
  if (!reads) return 'No access to any account'
  return [
    `Reads ${plural(reads!, 'account')}`,
    organises && `organises ${organises}`,
    drafts && `drafts in ${drafts}`,
  ]
    .filter(Boolean)
    .join(', ')
})

const clock = (at: number) =>
  new Date(at).toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })
const stop = computed(() => props.agent.changesStopped)
const until = computed(() =>
  stop.value?.type === 'until'
    ? { text: clock(stop.value.at), iso: new Date(stop.value.at).toISOString() }
    : null,
)

/** When it was last used, in the words of the row. */
const use = computed(() => {
  const { inUse, lastUsedAt } = props.agent
  if (inUse) return 'In use now'
  if (lastUsedAt === null) return 'Never used'
  const minutes = Math.round((props.now - lastUsedAt) / 60_000)
  if (minutes < 1) return 'Last used just now'
  if (minutes < 60) return `Last used ${plural(minutes, 'minute')} ago`
  const hours = Math.round(minutes / 60)
  if (hours < 24) return `Last used ${plural(hours, 'hour')} ago`
  return `Last used ${plural(Math.round(hours / 24), 'day')} ago`
})

async function run(work: () => Promise<unknown>, dialog = false) {
  if (dialog) busy.value = true
  try {
    await work()
    return true
  } catch (error) {
    ui.reportError(error)
    return false
  } finally {
    if (dialog) busy.value = false
    emit('changed')
  }
}
const fromDialog = (work: () => Promise<unknown>) => run(work, true)

const allow = (on: boolean) => run(() => useBackend().pauseAgent(props.agent.id, !on))

function choose(account: Account, event: Event) {
  const field = event.target as HTMLSelectElement
  const level = field.value as AgentLevel
  const was = levelIn(account.id)
  // The field shows what holds, until the app has said yes to something else.
  field.value = was
  if (level === was) return
  if (level !== 'none' && !agreed(account.id)) asking.value = { account, level }
  else void run(() => set(account, level, false))
}

const set = (account: Account, level: AgentLevel, consent: boolean) =>
  useBackend().setAgentLevel(props.agent.id, account.id, level, consent)

async function agree() {
  const asked = asking.value
  if (asked && (await fromDialog(() => set(asked.account, asked.level, true)))) asking.value = null
}

async function renew() {
  let key = ''
  if (!(await fromDialog(async () => (key = await useBackend().renewAgentKey(props.agent.id)))))
    return
  kind.value = kindOf(props.agent.name)
  fresh.value = key
  renewing.value = false
  // The dialog gives the focus back to its button first. Then a screen reader reads the heading
  // of what is new, which stands above that button.
  await nextTick()
  freshHeading.value?.focus()
}

async function remove() {
  if (!(await fromDialog(() => useBackend().removeAgent(props.agent.id)))) return
  removing.value = false
  emit('removed')
}
</script>

<template>
  <li class="border-b border-line">
    <button
      type="button"
      class="flex w-full items-center gap-3 px-1 py-3 text-left"
      :aria-expanded="open"
      :aria-controls="open ? `${id}-panel` : undefined"
      @click="emit('toggle')"
    >
      <span class="flex min-w-0 flex-1 flex-wrap items-center gap-x-4">
        <span class="min-w-40 flex-1"
          ><span class="block font-medium [overflow-wrap:anywhere]">{{ agent.name }}</span
          ><span class="block text-ink-3">{{ access }}</span></span
        >
        <span v-if="agent.paused" class="text-ink-3">Paused by you</span>
        <span v-else-if="agent.workStopped" class="text-warn">Stopped until you review</span>
        <span v-else-if="until" class="text-warn"
          >Changes limited until
          <time class="tabular" :datetime="until.iso">{{ until.text }}</time></span
        >
        <span v-else-if="stop" class="text-warn">Changes limited until you review</span>
        <span v-else class="text-ink-2">{{ use }}</span>
      </span>
      <ChevronDown
        class="size-4 shrink-0 text-ink-3 transition-transform"
        :class="open && 'rotate-180'"
        aria-hidden="true"
      />
    </button>

    <div v-if="open" :id="`${id}-panel`" class="px-1 pb-5">
      <p v-if="agent.workStopped" class="mb-3 max-w-[68ch] text-ink-2">
        <span class="text-warn">Stopped until you review.</span>
        The list below has more than {{ MOST.listed.toLocaleString() }} entries that are new since
        you last opened it, the most Sortwren keeps. Until you open it again, Sortwren refuses the
        searches, reads, changes and drafts of every agent.
      </p>
      <p v-else-if="until" class="mb-3 max-w-[68ch] text-ink-2">
        <span class="text-warn"
          >Changes limited until
          <time class="tabular" :datetime="until.iso">{{ until.text }}</time>.</span
        >
        It changed more than {{ (MOST.changes - MOST.call).toLocaleString() }} conversations in
        {{ MOST.minutes }} minutes. Sortwren allows {{ MOST.changes.toLocaleString() }} and refuses
        a change that would pass that. It can still read. Review what it did below.
      </p>
      <p v-else-if="stop" class="mb-3 max-w-[68ch] text-ink-2">
        <span class="text-warn">Changes limited until you review.</span>
        It changed more than {{ (MOST.beforeReview - MOST.call).toLocaleString() }} conversations
        since you last opened the list of what agents did. Sortwren allows
        {{ MOST.beforeReview.toLocaleString() }} and refuses a change that would pass that. It can
        still read. Review what it did below.
      </p>
      <p
        v-if="agent.lastUsedAt === null && !agent.inUse && !fresh"
        class="mb-3 max-w-[68ch] text-ink-2"
      >
        Never used. Run the command in a terminal to finish.
        <template v-if="helper"
          >If you no longer have it, make a new key to get the command again.</template
        >
      </p>

      <div v-if="fresh && helper" class="mb-4 border-y border-line py-4">
        <div class="flex flex-wrap items-center gap-x-6 gap-y-2">
          <h3 ref="freshHeading" tabindex="-1" class="min-w-48 flex-1 rounded-sm font-medium">
            The new command
          </h3>
          <select v-model="kind" class="field w-44!" aria-label="Show the command for">
            <option v-for="k in KINDS" :key="k.id" :value="k.id">{{ k.name }}</option>
          </select>
        </div>
        <Command class="mt-2" :kind="kind" :helper="helper" :secret="fresh" :agent="agent.name" />
      </div>

      <div>
        <Row
          :label="`Allow ${agent.name}`"
          :note="
            agent.paused
              ? 'Off. It cannot connect, and every call is refused. Its access is kept.'
              : undefined
          "
        >
          <Switch
            :label="`Allow ${agent.name}`"
            :model-value="!agent.paused"
            @update:model-value="allow"
          />
        </Row>
        <div
          v-for="a in mail.accounts"
          :key="a.id"
          class="flex min-h-13 flex-wrap items-center gap-x-6 gap-y-2 border-b border-line py-2.5"
        >
          <div class="min-w-48 flex-1">
            <p class="truncate font-medium" :title="a.email">{{ a.email }}</p>
            <p class="max-w-[62ch] text-ink-3">{{ LEVELS[RANK[levelIn(a.id)]]!.means }}</p>
          </div>
          <select
            class="field w-56! max-w-full"
            :aria-label="`Access of ${agent.name} to ${a.email}`"
            :value="levelIn(a.id)"
            @change="choose(a, $event)"
          >
            <option v-for="l in LEVELS" :key="l.id" :value="l.id">{{ l.label }}</option>
          </select>
        </div>
        <p v-if="!mail.accounts.length" class="border-b border-line py-3 text-ink-3">
          Add an email account to choose what an agent may do.
        </p>
      </div>

      <div class="mt-5 flex flex-wrap gap-2">
        <Btn v-if="helper" @click="renewing = true">Make a new key</Btn>
        <Btn variant="danger" @click="removing = true">Remove agent</Btn>
      </div>
    </div>

    <Modal
      v-if="asking"
      :title="`Let ${agent.name} read mail in ${asking.account.email}?`"
      :busy="busy"
      @close="asking = null"
    >
      <div class="space-y-3 px-5 pt-2 text-ink-2">
        <p>
          Mail that {{ agent.name }} reads in this account goes to the company behind the agent,
          under that company’s terms. Sortwren cannot see where it goes and shows no preview.
        </p>
        <p>
          It may include other people’s information. The access you chose is “{{
            label(asking.level)
          }}”. You can change it here at any time.
        </p>
      </div>
      <div class="flex flex-wrap justify-end gap-2 p-5">
        <Btn :disabled="busy" @click="asking = null">Keep it off</Btn
        ><Btn variant="primary" :loading="busy" @click="agree">Allow in this account</Btn>
      </div>
    </Modal>
    <Modal
      v-else-if="renewing"
      :title="`Make a new key for ${agent.name}?`"
      :busy="busy"
      @close="renewing = false"
    >
      <p class="px-5 pt-2 text-ink-2">
        The key it has now ends at once. {{ agent.name }} stops working until you run the new
        command. Its access stays as it is.
      </p>
      <div class="flex flex-wrap justify-end gap-2 p-5">
        <Btn :disabled="busy" @click="renewing = false">Keep the key</Btn
        ><Btn variant="primary" :loading="busy" @click="renew">Make a new key</Btn>
      </div>
    </Modal>
    <Modal v-else-if="removing" title="Remove this agent?" :busy="busy" @close="removing = false">
      <p class="px-5 pt-2 text-ink-2">
        {{ agent.name }} can no longer connect, and its access to your accounts ends. Nothing it did
        is undone, and its drafts stay. The key in its own settings stays behind and opens nothing.
      </p>
      <div class="flex flex-wrap justify-end gap-2 p-5">
        <Btn :disabled="busy" @click="removing = false">Keep agent</Btn
        ><Btn variant="danger" :loading="busy" @click="remove">Remove agent</Btn>
      </div>
    </Modal>
  </li>
</template>
