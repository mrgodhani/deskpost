<script setup lang="ts">
import { FileText, KeyRound, ListChecks, PenLine, Tag, X } from '@lucide/vue'
import { computed, nextTick, onBeforeUnmount, ref, useId } from 'vue'
import { restoreFocus } from '@/lib/focus'
import { cost, plural } from '@/lib/format'
import { SUPPORT_EMAIL, reportBody } from '@/lib/support'
import type { AiPreview, HiddenKind } from '@/lib/types'
import { useAi } from '@/stores/ai'
import { useCompose } from '@/stores/compose'
import { useMail } from '@/stores/mail'
import { usePanes } from '@/stores/panes'
import { useUi } from '@/stores/ui'
import Btn from '../ui/Btn.vue'
import IconBtn from '../ui/IconBtn.vue'

const ai = useAi()
const mail = useMail()
const compose = useCompose()
const panes = usePanes()
const ui = useUi()
const showPayload = ref(false)
const full = ref<HTMLElement | null>(null)
const [reminder, payload] = [useId(), useId()]
const opener = document.activeElement
onBeforeUnmount(() => void nextTick(() => ai.isOpen || restoreFocus(opener)))

/** The text opens above the buttons, which stay at the bottom and would cover it. */
async function togglePayload() {
  showPayload.value = !showPayload.value
  await nextTick()
  full.value?.scrollIntoView({ block: 'end' })
}

/** A key that waits for its conditions to be confirmed. */
const waiting = computed(() => ai.providers.find((p) => p.blockedReason))
const preview = computed(() => ('preview' in ai.stage ? ai.stage.preview : null))
/**
 * The request is on screen. Unless the pane is beside the list, it may take all of it under the
 * toolbar, so that it can be read.
 */
const asking = computed(() => ai.stage.name === 'review' || ai.stage.name === 'running')
const suggested = computed(() => {
  if (ai.stage.name !== 'done' || ai.stage.result.type !== 'category') return null
  const { categoryId, reason } = ai.stage.result
  return { category: categoryId ? mail.categoryById.get(categoryId) : undefined, reason }
})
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
  return `${parts.join(', ') || 'Nothing recognised'}. Sortwren can miss some.`
})
const verb = {
  summarize: 'Send and summarise',
  draftReply: 'Send and draft a reply',
  categorize: 'Send and suggest a category',
}

const report = (about: AiPreview) =>
  compose.write([{ name: null, email: SUPPORT_EMAIL }], 'Report of an AI answer', reportBody(about))
async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text)
    ui.toast('Copied')
  } catch {
    ui.toast('The text could not be copied. Select it and copy it instead.', { tone: 'error' })
  }
}
async function useDraft(text: string) {
  // Otherwise the answer stays here, as it would have to be paid for again.
  if (await compose.respond('reply', undefined, text)) ai.close()
}
async function accept(categoryId: string) {
  if (ai.threadId === null) return
  // The one the request was made for, whatever is selected by now.
  await mail.apply({ type: 'categorize', categoryId, learn: false }, { ids: [ai.threadId] })
  ai.close()
}
</script>

<template>
  <section
    class="slide-up overflow-y-auto border-t border-line-strong bg-surface"
    :class="preview && asking && panes.reading !== 'right' ? 'min-h-0' : 'max-h-[62%] shrink-0'"
    aria-label="Ask AI"
  >
    <div class="flex h-11 items-center gap-2 pr-3 pl-8 max-[680px]:pl-4">
      <h2 class="font-semibold">
        {{ asking ? `What goes to ${preview?.providerName}` : 'Ask AI' }}
      </h2>
      <IconBtn :icon="X" label="Close" class="ml-auto" @click="ai.close()" />
    </div>

    <div class="px-8 pb-6 max-[680px]:px-4" aria-live="polite">
      <div v-if="!ai.active && ai.stage.name === 'choose'" class="flex items-start gap-4">
        <KeyRound
          class="mt-0.5 size-5 shrink-0 text-ink-3"
          :stroke-width="1.75"
          aria-hidden="true"
        />
        <div>
          <p v-if="waiting" class="max-w-[62ch]">
            AI is off. Your {{ waiting.name }} key is saved, but you have not confirmed its
            conditions yet.
          </p>
          <p v-else class="max-w-[62ch]">
            AI is off. To use it, add your own key for OpenAI, Claude, Gemini or OpenRouter. When
            you ask AI about a conversation, you see the request before it is sent.
          </p>
          <Btn data-clear variant="primary" class="mt-3" @click="ui.openSettings('ai')">{{
            waiting ? 'Open AI settings' : 'Set up AI'
          }}</Btn>
        </div>
      </div>

      <template v-else-if="ai.stage.name === 'choose'">
        <div data-clear class="flex flex-wrap gap-2">
          <Btn @click="ai.prepare('summarize')"><ListChecks aria-hidden="true" />Summarise</Btn>
          <Btn @click="ai.prepare('categorize')"><Tag aria-hidden="true" />Suggest a category</Btn>
        </div>
        <form
          data-clear
          class="mt-3 flex max-w-2xl gap-2"
          @submit.prevent="ai.prepare('draftReply')"
        >
          <input
            v-model="ai.instruction"
            class="field"
            placeholder="What should the reply say? Optional."
            aria-label="Instruction for the reply"
            @keydown.stop.esc="ai.close()"
          />
          <Btn type="submit"><PenLine aria-hidden="true" />Draft a reply</Btn>
        </form>
        <p class="mt-3 text-sm text-ink-3">
          Uses {{ ai.active?.name }}. You see the request before it is sent.
        </p>
      </template>

      <p v-else-if="ai.stage.name === 'preparing'" class="text-ink-3">
        Preparing the request on this computer
      </p>

      <template v-else-if="(ai.stage.name === 'review' || ai.stage.name === 'running') && preview">
        <dl
          class="grid max-w-3xl grid-cols-[10.5rem_1fr] max-[680px]:grid-cols-[7.5rem_1fr] border-t border-line [&>*]:border-b [&>*]:border-line [&>*]:py-1.5 max-[680px]:[&>*]:py-1 short:[&>*]:py-1 [&>dt]:text-ink-3"
        >
          <dt>Goes to</dt>
          <dd>{{ preview.host }}, using your key</dd>
          <dt>Model</dt>
          <dd>{{ preview.model }}</dd>
          <dt>Contains</dt>
          <dd>
            {{ plural(preview.messageCount, 'message') }}, {{ plural(preview.wordCount, 'word') }},
            no attachment contents
          </dd>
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
          class="sticky bottom-0 -mb-6 bg-surface pt-3 pb-5 max-[680px]:pt-2 max-[680px]:pb-4 short:pt-2 short:pb-4"
        >
          <p :id="reminder" class="max-w-[72ch] text-ink-2">
            This may contain other people's information. Send it only if you are allowed to share it
            with {{ preview.providerName }}.
          </p>
          <div data-clear="first" class="mt-3 flex flex-wrap gap-2">
            <Btn
              variant="primary"
              :loading="ai.stage.name === 'running'"
              :aria-describedby="reminder"
              @click="ai.send()"
              >{{
                ai.stage.name === 'running'
                  ? `Waiting for ${preview.providerName}`
                  : verb[preview.task]
              }}</Btn
            >
            <Btn variant="ghost" @click="ai.back()">{{
              ai.stage.name === 'running' ? 'Ignore the answer' : 'Cancel'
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

      <template v-else-if="ai.stage.name === 'done'">
        <template v-if="ai.stage.result.type === 'text'">
          <div class="selectable max-w-[72ch] text-md leading-relaxed whitespace-pre-wrap">
            {{ ai.stage.result.text }}
          </div>
          <div data-clear class="mt-4 flex gap-2">
            <Btn
              v-if="ai.task === 'draftReply'"
              variant="primary"
              @click="useDraft(ai.stage.result.text)"
              >Edit as a reply</Btn
            >
            <Btn @click="copy(ai.stage.result.text)">Copy</Btn>
            <Btn variant="ghost" @click="ai.back()">Ask something else</Btn>
          </div>
        </template>
        <template v-else-if="suggested">
          <p v-if="suggested.category" class="max-w-[72ch]">
            Suggests <strong class="font-semibold">{{ suggested.category.name }}</strong>, because
            {{ suggested.reason }}.
          </p>
          <p v-else>None of your categories fits this conversation well.</p>
          <div data-clear class="mt-4 flex gap-2">
            <Btn v-if="suggested.category" variant="primary" @click="accept(suggested.category.id)"
              >Move to {{ suggested.category.name }}</Btn
            >
            <Btn variant="ghost" @click="ai.back()">Ask something else</Btn>
          </div>
        </template>
        <p class="mt-3 text-sm text-ink-3">
          AI can be wrong. Check it before you rely on it.
          <button
            v-if="SUPPORT_EMAIL && preview"
            type="button"
            class="link"
            @click="report(preview)"
          >
            Report this answer
          </button>
        </p>
      </template>

      <template v-else-if="ai.stage.name === 'failed'">
        <p class="max-w-[72ch] text-danger">{{ ai.stage.message }}</p>
        <div data-clear class="mt-3 flex gap-2">
          <Btn @click="ai.stage.retry ? ai.prepare(ai.task) : ai.back()">{{
            ai.stage.retry ? 'Try again' : 'Back'
          }}</Btn>
          <Btn variant="ghost" @click="ui.openSettings('ai')">AI settings</Btn>
        </div>
      </template>
    </div>
  </section>
</template>
