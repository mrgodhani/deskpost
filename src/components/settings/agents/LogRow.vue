<script setup lang="ts">
import { computed, nextTick, ref, useId, watch } from 'vue'
import { toAppError, useBackend } from '@/lib/api'
import { restoreFocus } from '@/lib/focus'
import { fileSize, fullDate, plural } from '@/lib/format'
import type { Address, AgentHandedOver } from '@/lib/types'
import { useMail } from '@/stores/mail'
import { usePanes } from '@/stores/panes'
import { useUi } from '@/stores/ui'
import Btn from '../../ui/Btn.vue'
import {
  byWhom,
  happened,
  narrowed,
  outcome,
  settledIn,
  undoable,
  unfinished,
  type Listed,
  type Names,
  type Settled,
} from './log'

/** One thing an agent did: what, who and when in a row, and opened in place, the rest. */
const props = defineProps<{
  row: Listed
  open: boolean
  /** The time, so that Undo ends when the change is a day old. */
  now: number
  /** How the person's Undo went here, where the list does not say it itself. */
  settled: Settled | null
  /** Its Undo is being asked for. */
  undoing: boolean
  /** Room for Undo is kept beside every row, so that the times stand under each other. */
  aligned: boolean
}>()
const emit = defineEmits<{ toggle: []; undo: [] }>()

const mail = useMail()
const panes = usePanes()
const ui = useUi()
const id = useId()

const names: Names = {
  account: (accountId) =>
    mail.accounts.find((account) => account.id === accountId)?.email ?? 'an account that is gone',
  category: (categoryId) => mail.categoryById.get(categoryId)?.name ?? null,
}

const what = computed(() => happened(props.row, names))
const who = computed(() => byWhom(props.row, names))
const settled = computed(() => settledIn(props.row, props.now) ?? props.settled)
const said = computed(() => (settled.value ? outcome(settled.value) : ''))
const offered = computed(() => undoable(props.row) && !settled.value)
const first = computed(() => props.row.first)
const unanswered = computed(() => unfinished(props.row))
const filters = computed(() => narrowed(first.value.filters, names))

/** What the conversations below are, in a few words. */
const about = computed(() => {
  const { tool, refusal } = first.value
  const count = props.row.threads.length
  if (refusal !== null || !count) return ''
  if (tool === 'search') return `It was given ${plural(props.row.returned, 'conversation')}:`
  if (tool === 'undo') return 'Put back:'
  if (tool === 'change') return count === 1 ? 'The conversation:' : 'The conversations:'
  return ''
})

/** What stands under a change besides its conversations. */
const notes = computed(() => {
  const { row } = props
  const lines: string[] = []
  if (first.value.tool !== 'change' || first.value.refusal !== null) return lines
  if (first.value.change?.type === 'snooze')
    lines.push(`Snoozed until ${fullDate(first.value.change.until)}.`)
  if (row.accountIds.length > 1 && offered.value)
    lines.push(
      `This was one change in ${row.accountIds.length} accounts. Undo takes back all of it.`,
    )
  const back = row.entries.flatMap((entry) => entry.undone ?? [])
  const byAgent = back.reduce((sum, undone) => sum + undone.byAgent, 0)
  const count = back.reduce((sum, undone) => sum + undone.count, 0)
  const agent = back.find((undone) => undone.by)?.by
  if (count)
    lines.push(
      `Put back on ${fullDate(Math.max(...back.map((undone) => undone.at)))}` +
        (agent && byAgent < count ? `, ${byAgent.toLocaleString()} of them by ${agent}.` : '.'),
    )
  return lines
})

/** What a read handed over, once asked for. It is gone when the row closes. */
const handed = ref<AgentHandedOver | null>(null)
/** A read that was answered with nothing: there is nothing to show again. */
const emptyRead = computed(
  () =>
    first.value.tool === 'read' &&
    first.value.refusal === null &&
    !unanswered.value &&
    !props.row.returned,
)
/** How much of the conversation the call handed over: "3 of 12 messages". */
const share = computed(() => {
  const { given = 0, now = 0 } = handed.value ?? {}
  return given < now
    ? `${given.toLocaleString()} of ${plural(now, 'message')}`
    : plural(given, 'message')
})
const loading = ref(false)
const problem = ref('')
let asked = 0

watch(
  () => props.open,
  () => {
    asked++
    handed.value = null
    loading.value = false
    problem.value = ''
  },
)

/** Shows it, or puts it away again. The button stays, so the focus has a place. */
async function show() {
  if (handed.value) return void (handed.value = null)
  const mine = ++asked
  loading.value = true
  problem.value = ''
  try {
    const answer = await useBackend().agentHandedOver(first.value.id)
    if (mine === asked) handed.value = answer
  } catch (error) {
    if (mine === asked) problem.value = toAppError(error).message
  } finally {
    if (mine === asked) loading.value = false
  }
}

const person = ({ name, email }: Address) => (name?.trim() ? `${name.trim()} <${email}>` : email)
const people = (list: Address[]) => list.map(person).join(', ')

/** The conversation in the mail view, as it is now. The focus goes to the reading pane. */
async function read(threadId: number) {
  // Drafts and Outbox have no pane for it, and it must not be open where nobody sees it.
  if (!mail.listPlace) mail.go('inbox')
  // Where the two take turns, the list keeps the place for as long as something is selected.
  if (panes.reading === 'turns') mail.checked = new Set()
  ui.screen = 'mail'
  void mail.open(threadId)
  await nextTick()
  restoreFocus()
}
</script>

<template>
  <li class="flex flex-wrap items-start border-b border-line" :data-call="row.call">
    <button
      type="button"
      class="flex min-w-0 flex-1 flex-wrap items-baseline gap-x-4 px-1 py-2.5 text-left hover:bg-hover"
      :aria-expanded="props.open"
      :aria-controls="props.open ? `${id}-panel` : undefined"
      @click="emit('toggle')"
    >
      <span class="min-w-32 flex-1"
        ><span
          class="block font-medium [overflow-wrap:anywhere]"
          :class="!props.open && 'line-clamp-2'"
          >{{ what }}</span
        ><span class="block text-ink-3 [overflow-wrap:anywhere]">{{ who }}</span
        ><span v-if="said" class="block text-ink-3">{{ said }}</span></span
      >
      <time
        class="tabular shrink-0 text-sm text-ink-3"
        :datetime="new Date(first.at).toISOString()"
        >{{ fullDate(first.at) }}</time
      >
    </button>
    <div
      v-if="offered || aligned"
      class="flex w-16 shrink-0 justify-end pt-1.25"
      :class="!offered && 'max-sm:hidden'"
    >
      <Btn
        v-if="offered"
        variant="ghost"
        class="px-2.5!"
        data-undo
        :disabled="undoing"
        :aria-label="`Undo: ${what.charAt(0).toLowerCase()}${what.slice(1)}, ${fullDate(first.at)}`"
        @click="emit('undo')"
        >Undo</Btn
      >
    </div>

    <div v-if="props.open" :id="`${id}-panel`" class="w-full px-1 pb-4 text-ink-2">
      <div class="max-w-[68ch] space-y-2">
        <template v-if="first.refusal !== null">
          <p>
            {{ first.agentName }} was told:
            <span class="selectable">“{{ first.refusal }}”</span>
          </p>
          <p v-if="first.times > 1" class="text-ink-3">
            Refusals of one kind within 10 minutes are listed together, and so are all of one kind
            while agents are stopped until you review. The time is that of the first.
          </p>
        </template>
        <p v-else-if="unanswered">
          Sortwren listed this before it answered, and the answer never left. Nothing was handed
          over.
        </p>
        <template v-else>
          <p v-if="first.tool === 'search' && filters">Only mail that is: {{ filters }}.</p>
          <p v-if="first.tool === 'search' && !row.threads.length">
            It was given nothing: no mail that it may see matched.
          </p>
          <p v-if="first.tool === 'write_draft' || first.tool === 'change_draft'">
            The draft is in Drafts with the name of the agent, until you send or discard it. Only
            you can send it.
          </p>
          <p v-for="line in notes" :key="line">{{ line }}</p>
        </template>

        <template v-if="row.threads.length && !unanswered">
          <p v-if="about">{{ about }}</p>
          <ul class="space-y-0.5">
            <li v-for="thread in row.threads" :key="thread.threadId">
              <button
                type="button"
                class="rounded py-0.5 text-left text-ink underline underline-offset-2 [overflow-wrap:anywhere] hover:bg-hover"
                @click="read(thread.threadId)"
              >
                {{ thread.subject.trim() || 'No subject' }}
              </button>
            </li>
          </ul>
        </template>

        <p v-if="emptyRead">It was given nothing in this call.</p>
        <template v-else-if="first.tool === 'read' && first.refusal === null && !unanswered">
          <Btn class="mt-1!" :loading="loading" :aria-expanded="!!handed" @click="show">{{
            handed ? 'Hide what was handed over' : 'Show what was handed over'
          }}</Btn>
          <p v-if="problem" role="alert">{{ problem }}</p>
          <template v-if="handed">
            <p class="pt-1 text-ink-3">
              The agent was given {{ share }} in this call. This is the whole conversation as it is
              now, built again with the details that Sortwren recognises replaced, as they were for
              the agent. A message that came since is in it too.
            </p>
            <div
              tabindex="0"
              role="group"
              aria-label="What was handed over"
              class="selectable max-h-72 overflow-auto rounded-md bg-sunken p-3 text-sm [overflow-wrap:anywhere]"
            >
              <p class="font-medium text-ink">{{ handed.subject.trim() || 'No subject' }}</p>
              <p v-if="handed.category">
                Category: {{ handed.category
                }}<template v-if="handed.reason">, because {{ handed.reason }}</template>
              </p>
              <p>{{ plural(handed.replaced, 'detail') }} replaced</p>
              <div
                v-for="(message, at) in handed.messages"
                :key="at"
                class="mt-3 border-t border-line pt-3"
              >
                <p>From: {{ person(message.from) }}</p>
                <p v-if="message.to.length">To: {{ people(message.to) }}</p>
                <p v-if="message.cc.length">Cc: {{ people(message.cc) }}</p>
                <p>
                  Date:
                  <time :datetime="new Date(message.date).toISOString()">{{
                    fullDate(message.date)
                  }}</time>
                </p>
                <p v-if="message.subject.trim()">Subject: {{ message.subject }}</p>
                <p class="mt-2 whitespace-pre-wrap text-ink">{{ message.text }}</p>
                <p v-if="message.attachments.length" class="mt-2">
                  Files, by name and size only:
                  {{
                    message.attachments
                      .map((file) => `${file.name} (${fileSize(file.size)})`)
                      .join(', ')
                  }}
                </p>
              </div>
            </div>
          </template>
        </template>
      </div>
    </div>
  </li>
</template>
