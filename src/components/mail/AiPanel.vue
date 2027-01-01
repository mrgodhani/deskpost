<script setup lang="ts">
import { ListChecks, PenLine, Tag, X } from '@lucide/vue'
import { computed, nextTick, onBeforeUnmount } from 'vue'
import { restoreFocus } from '@/lib/focus'
import { useAi } from '@/stores/ai'
import { useCompose } from '@/stores/compose'
import { useMail } from '@/stores/mail'
import { usePanes } from '@/stores/panes'
import Btn from '../ui/Btn.vue'
import IconBtn from '../ui/IconBtn.vue'
import AiRequest from './AiRequest.vue'

const ai = useAi()
const mail = useMail()
const compose = useCompose()
const panes = usePanes()
const opener = document.activeElement
onBeforeUnmount(() => void nextTick(() => ai.isOpen || restoreFocus(opener)))

const suggested = computed(() => {
  if (ai.stage.name !== 'done' || ai.stage.result.type !== 'category') return null
  const { categoryId, reason } = ai.stage.result
  return { category: categoryId ? mail.categoryById.get(categoryId) : undefined, reason }
})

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
  <!--
    While the request is on screen it may take all of the pane under the toolbar, so that it can be
    read, unless the pane is beside the list.
  -->
  <section
    class="slide-up overflow-y-auto border-t border-line-strong bg-surface"
    :class="ai.asking && panes.reading !== 'right' ? 'min-h-0' : 'max-h-[62%] shrink-0'"
    aria-label="Ask AI"
  >
    <div class="flex h-11 items-center gap-2 pr-3 pl-8 max-[680px]:pl-4">
      <h2 class="font-semibold">
        {{ ai.asking ? `What goes to ${ai.preview?.providerName}` : 'Ask AI' }}
      </h2>
      <IconBtn :icon="X" label="Close" class="ml-auto" @click="ai.close()" />
    </div>

    <AiRequest
      class="px-8 pb-6 max-[680px]:px-4"
      :stage="ai.stage"
      @send="ai.send()"
      @back="ai.back()"
      @retry="ai.retry()"
    >
      <template #choose>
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
      </template>
      <template #done="{ text, copy }">
        <template v-if="suggested">
          <p v-if="suggested.category" class="max-w-[72ch]">
            Suggests <strong class="font-semibold">{{ suggested.category.name }}</strong>, because
            {{ suggested.reason }}.
          </p>
          <p v-else>None of your categories fits this conversation well.</p>
        </template>
        <div data-clear class="mt-4 flex gap-2">
          <Btn v-if="suggested?.category" variant="primary" @click="accept(suggested.category.id)"
            >Move to {{ suggested.category.name }}</Btn
          >
          <template v-else-if="text">
            <Btn v-if="ai.task === 'draftReply'" variant="primary" @click="useDraft(text)"
              >Edit as a reply</Btn
            >
            <Btn @click="copy(text)">Copy</Btn>
          </template>
          <Btn variant="ghost" @click="ai.back()">Ask something else</Btn>
        </div>
      </template>
    </AiRequest>
  </section>
</template>
