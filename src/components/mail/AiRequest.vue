<script setup lang="ts">
import { FileText, KeyRound } from '@lucide/vue'
import { computed, nextTick, ref, useId } from 'vue'
import { cost, plural } from '@/lib/format'
import { SUPPORT_EMAIL, reportBody } from '@/lib/support'
import type { AiPreview, AiTask, HiddenKind } from '@/lib/types'
import { useAi } from '@/stores/ai'
import type { AiStage } from '@/stores/airequest'
import { useCompose } from '@/stores/compose'
import { useUi } from '@/stores/ui'
import Btn from '../ui/Btn.vue'

/**
 * A request to AI at each of its stages: what is sent, where, and what came back. The question is
 * the `choose` slot. What can be done with the answer is the `done` slot, which gets its text.
 */
const props = defineProps<{ stage: AiStage }>()
/** `report` comes before the report opens, in the composer, where another message may be open. */
const emit = defineEmits<{ send: []; back: []; retry: []; report: [] }>()
const ai = useAi()
const compose = useCompose()
const ui = useUi()
const showPayload = ref(false)
const full = ref<HTMLElement | null>(null)
const [reminder, payload] = [useId(), useId()]

/** The text opens above the buttons, which stay at the bottom and would cover it. */
async function togglePayload() {
  showPayload.value = !showPayload.value
  await nextTick()
  full.value?.scrollIntoView({ block: 'end' })
}

/** A key that waits for its conditions to be confirmed. */
const waiting = computed(() => ai.providers.find((p) => p.blockedReason))
const preview = computed(() => ('preview' in props.stage ? props.stage.preview : null))
const hidden: Record<HiddenKind, (n: number) => string> = {
  email: (n) => plural(n, 'email address', 'email addresses'),
  phone: (n) => plural(n, 'phone number'),
  card: (n) => plural(n, 'card number'),
  bankAccount: (n) => plural(n, 'bank account'),
  identityNumber: (n) => plural(n, 'identity number'),
  birthDate: (n) => plural(n, 'date of birth', 'dates of birth'),
  password: (n) => plural(n, 'password'),
  key: (n) => plural(n, 'key'),
  signInCode: (n) => plural(n, 'sign-in code'),
  link: (n) => `details in ${plural(n, 'link')}`,
}
/** Never sounds complete, because names and much else cannot be recognised. */
const removed = computed(() => {
  const parts = preview.value?.hidden.map((h) => hidden[h.kind](h.count)) ?? []
  return `${parts.join(', ') || 'Nothing recognised'}. Deskpost can miss some.`
})
const contains = (about: AiPreview) =>
  about.task === 'draftMessage'
    ? 'Your instruction, your name, the date, the subject, the names in To and whether there is a signature. Not the text of the message, and no attachments'
    : `${plural(about.messageCount, 'message')}, ${plural(about.wordCount, 'word')}, no attachment contents`
const verb: Record<AiTask, string> = {
  summarize: 'Send and summarise',
  draftReply: 'Send and draft a reply',
  draftMessage: 'Send and draft the message',
  categorize: 'Send and suggest a category',
}

async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text)
    ui.toast('Copied')
  } catch {
    ui.toast('The text could not be copied. Select it and copy it instead.', { tone: 'error' })
  }
}
const report = (about: AiPreview) => {
  emit('report')
  void compose.write(
    [{ name: null, email: SUPPORT_EMAIL }],
    'Report of an AI answer',
    reportBody(about),
  )
}
</script>

<template>
  <div class="bg-inherit" aria-live="polite">
    <div v-if="!ai.active && stage.name === 'choose'" class="flex items-start gap-4">
      <KeyRound class="mt-0.5 size-5 shrink-0 text-ink-3" :stroke-width="1.75" aria-hidden="true" />
      <div>
        <p v-if="waiting" class="max-w-[62ch]">
          AI is off. Your {{ waiting.name }} key is saved, but you have not confirmed its conditions
          yet.
        </p>
        <p v-else class="max-w-[62ch]">
          AI is off. To use it, add your own key for OpenAI, Claude, Gemini or OpenRouter. When you
          ask AI, you see the request before it is sent.
        </p>
        <Btn data-clear variant="primary" class="mt-3" @click="ui.openSettings('ai')">{{
          waiting ? 'Open AI settings' : 'Set up AI'
        }}</Btn>
      </div>
    </div>

    <template v-else-if="stage.name === 'choose'">
      <slot name="choose" />
      <p class="mt-3 text-sm text-ink-3">
        Uses {{ ai.active?.name }}. You see the request before it is sent.
      </p>
    </template>

    <p v-else-if="stage.name === 'preparing'" class="text-ink-3">
      Preparing the request on this computer
    </p>

    <template v-else-if="(stage.name === 'review' || stage.name === 'running') && preview">
      <dl
        class="grid max-w-3xl grid-cols-[10.5rem_1fr] max-[680px]:grid-cols-[7.5rem_1fr] border-t border-line [&>*]:border-b [&>*]:border-line [&>*]:py-1.5 max-[680px]:[&>*]:py-1 short:[&>*]:py-1 [&>dt]:text-ink-3"
      >
        <dt>Goes to</dt>
        <dd>{{ preview.host }}, using your key</dd>
        <dt>Model</dt>
        <dd>{{ preview.model }}</dd>
        <dt>Contains</dt>
        <dd>{{ contains(preview) }}</dd>
        <dt>Removed first</dt>
        <dd>{{ removed }}</dd>
        <dt>Estimated cost</dt>
        <dd>{{ cost(preview.estimatedCostUsd) }}</dd>
        <dt>Kept by provider</dt>
        <dd>{{ preview.retention }}</dd>
      </dl>
      <pre
        v-if="showPayload"
        :id="payload"
        ref="full"
        tabindex="0"
        class="selectable mt-3 max-h-56 scroll-mb-32 max-w-3xl overflow-auto rounded-md bg-sunken p-3 font-sans text-sm leading-relaxed whitespace-pre-wrap text-ink-2 [overflow-wrap:anywhere]"
        >{{ preview.payload }}</pre>
      <div
        class="sticky bottom-0 -mb-6 bg-inherit pt-3 pb-5 max-[680px]:pt-2 max-[680px]:pb-4 short:pt-2 short:pb-4"
      >
        <p :id="reminder" class="max-w-[72ch] text-ink-2">
          This may contain other people's information. Send it only if you are allowed to share it
          with {{ preview.providerName }}.
        </p>
        <div data-clear="first" class="mt-3 flex flex-wrap gap-2">
          <Btn
            variant="primary"
            :loading="stage.name === 'running'"
            :aria-describedby="reminder"
            @click="emit('send')"
            >{{
              stage.name === 'running' ? `Waiting for ${preview.providerName}` : verb[preview.task]
            }}</Btn
          >
          <Btn variant="ghost" @click="emit('back')">{{
            stage.name === 'running' ? 'Ignore the answer' : 'Cancel'
          }}</Btn>
          <!-- Here, and not under the facts, so that it is in view however low the window is. -->
          <Btn
            variant="ghost"
            :aria-expanded="showPayload"
            :aria-controls="showPayload ? payload : undefined"
            @click="togglePayload"
            ><FileText aria-hidden="true" />{{
              showPayload ? 'Hide the full text' : 'Read the full text'
            }}</Btn
          >
        </div>
      </div>
    </template>

    <template v-else-if="stage.name === 'done'">
      <div
        v-if="stage.result.type === 'text'"
        class="selectable max-w-[72ch] text-md leading-relaxed whitespace-pre-wrap"
      >
        {{ stage.result.text }}
      </div>
      <slot
        name="done"
        :text="stage.result.type === 'text' ? stage.result.text : ''"
        :copy="copy"
      />
      <p class="mt-3 text-sm text-ink-3">
        AI can be wrong. Check it before you rely on it.
        <button v-if="SUPPORT_EMAIL && preview" type="button" class="link" @click="report(preview)">
          Report this answer
        </button>
      </p>
    </template>

    <template v-else-if="stage.name === 'failed'">
      <p class="max-w-[72ch] text-danger">{{ stage.message }}</p>
      <div data-clear class="mt-3 flex gap-2">
        <Btn @click="stage.retry ? emit('retry') : emit('back')">{{
          stage.retry ? 'Try again' : 'Back'
        }}</Btn>
        <Btn variant="ghost" @click="ui.openSettings('ai')">AI settings</Btn>
      </div>
    </template>
  </div>
</template>
