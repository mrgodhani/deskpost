<script setup lang="ts">
import { PenLine, X } from '@lucide/vue'
import { nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import { useBackend } from '@/lib/api'
import { onFocusLost, restoreFocus } from '@/lib/focus'
import type { Draft } from '@/lib/types'
import { useAi } from '@/stores/ai'
import { useAiRequest } from '@/stores/airequest'
import Btn from '../ui/Btn.vue'
import IconBtn from '../ui/IconBtn.vue'
import AiRequest from './AiRequest.vue'

/** Asks AI for the text of a new message. The answer is only a suggestion until it is used. */
const props = defineProps<{ draft: Draft }>()
const emit = defineEmits<{ close: []; use: [text: string] }>()
const ai = useAi()
const { stage, preview, asking, back, prepare, send, retry } = useAiRequest()
const instruction = ref('')
const root = ref<HTMLElement>()
const field = ref<HTMLTextAreaElement>()

const opener = document.activeElement
onBeforeUnmount(() => void nextTick(() => restoreFocus(opener)))
// The keys of the message and of this panel need the focus to stay in here at every stage.
const place = () => (field.value ?? root.value)?.focus()
onMounted(place)
onFocusLost(() => !!root.value?.contains(document.activeElement), place)

const ask = () =>
  prepare(() =>
    useBackend().prepareAiMessage({
      accountId: props.draft.accountId,
      to: props.draft.to,
      subject: props.draft.subject,
      instruction: instruction.value.trim(),
      provider: ai.active?.settings.provider ?? null,
    }),
  )

function keys(e: KeyboardEvent) {
  const submit = e.key === 'Enter' && (e.metaKey || e.ctrlKey)
  if (!submit && e.key !== 'Escape') return
  // In here they are never for the message, which Ctrl or ⌘ with Enter would send.
  e.preventDefault()
  e.stopPropagation()
  if (!submit) emit('close')
  else if (stage.value.name === 'choose' && instruction.value.trim()) void ask()
}
</script>

<template>
  <section
    ref="root"
    tabindex="-1"
    class="slide-up overflow-y-auto rounded-b-xl border-t border-line-strong bg-raised outline-none"
    :class="asking ? 'min-h-0' : 'max-h-[62%] shrink-0'"
    aria-label="Draft with AI"
    @keydown="keys"
  >
    <div class="flex h-11 items-center gap-2 pr-2 pl-5">
      <h3 class="font-semibold">
        {{ asking ? `What goes to ${preview?.providerName}` : 'Draft with AI' }}
      </h3>
      <IconBtn :icon="X" label="Close" class="ml-auto" @click="emit('close')" />
    </div>
    <AiRequest class="px-5 pb-6" :stage="stage" @send="send" @back="back" @retry="retry">
      <template #choose>
        <form data-clear @submit.prevent="ask">
          <textarea
            ref="field"
            v-model="instruction"
            class="field"
            rows="3"
            maxlength="4000"
            placeholder="What should the message say?"
            aria-label="Instruction for the message"
          />
          <Btn type="submit" class="mt-2" :disabled="!instruction.trim()"
            ><PenLine aria-hidden="true" />Draft the message</Btn
          >
        </form>
      </template>
      <template #done="{ text, copy }">
        <div data-clear class="mt-4 flex flex-wrap gap-2">
          <Btn variant="primary" @click="emit('use', text)">Add to the message</Btn>
          <Btn @click="copy(text)">Copy</Btn>
          <Btn variant="ghost" @click="back">Change the instruction</Btn>
        </div>
      </template>
    </AiRequest>
  </section>
</template>
