<script setup lang="ts">
import { ArrowLeft, Forward, Reply, ReplyAll } from '@lucide/vue'
import { computed, nextTick, ref, watch } from 'vue'
import { useBackend } from '@/lib/api'
import { restoreFocus, onFocusLost } from '@/lib/focus'
import { participants } from '@/lib/format'
import type { Address } from '@/lib/types'
import { useAi } from '@/stores/ai'
import { useCompose } from '@/stores/compose'
import { useMail } from '@/stores/mail'
import { usePanes } from '@/stores/panes'
import { useSettings } from '@/stores/settings'
import { useUi } from '@/stores/ui'
import Btn from '../ui/Btn.vue'
import Dot from '../ui/Dot.vue'
import Keys from '../ui/Keys.vue'
import Modal from '../ui/Modal.vue'
import AiPanel from './AiPanel.vue'
import CategoryMenu from './CategoryMenu.vue'
import Composer from './Composer.vue'
import MailboxesButton from './MailboxesButton.vue'
import MessageCard from './MessageCard.vue'
import Toolbar from './Toolbar.vue'
import ViewMenu from './ViewMenu.vue'

defineProps<{
  /** The list is not on screen, so this pane leads back to it. */
  back?: boolean
}>()
const mail = useMail()
const compose = useCompose()
const ai = useAi()
const panes = usePanes()
const ui = useUi()
const settings = useSettings()
const toolbar = ref<InstanceType<typeof Toolbar>>()
const expanded = ref<Set<number>>(new Set())
const confirming = ref(false)
const pane = ref<HTMLElement>()
const busy = ref(false)

const detail = computed(() => mail.detail)
const category = computed(() => mail.categoryById.get(detail.value?.summary.categoryId ?? ''))
/** Who a reply to the last message goes to. Until Rust has said, the button is named "Reply". */
const answered = ref<Address[]>([])
watch(
  () => detail.value?.messages.at(-1)?.id,
  async (id) => {
    answered.value = []
    const last = detail.value?.messages.at(-1)
    if (!last) return
    // Without an answer the button keeps its short name. Pressing it says what is wrong.
    const reply = await useBackend()
      .reply(last, 'reply', '')
      .catch(() => null)
    if (reply && detail.value?.messages.at(-1)?.id === id) answered.value = reply.to
  },
  { immediate: true },
)
const replyLabel = computed(() =>
  answered.value.length ? `Reply to ${participants(answered.value)}` : 'Reply',
)
const recipients = computed(() => {
  const last = detail.value?.messages.at(-1)
  return last ? last.to.length + last.cc.length : 0
})

watch(
  () => detail.value?.summary.id,
  () => {
    const messages = detail.value?.messages ?? []
    expanded.value = new Set(
      messages.filter((m, i) => m.unread || i === messages.length - 1).map((m) => m.id),
    )
  },
  { immediate: true },
)
watch(
  () => mail.openId,
  () => ai.close(),
)

/** Brings the message being answered to the top of the space the reply leaves. */
watch(
  () => compose.docked && compose.draft?.sourceMessageId,
  async (id) => {
    if (!id) return
    if (!expanded.value.has(id)) toggle(id)
    await nextTick()
    document.getElementById(`message-${id}`)?.scrollIntoView?.({ block: 'start' })
  },
)

function toggle(id: number) {
  const next = new Set(expanded.value)
  if (!next.delete(id)) next.add(id)
  expanded.value = next
}

async function unsubscribe() {
  const message = detail.value?.messages.findLast((m) => m.canUnsubscribe)
  if (!message) return
  busy.value = true
  try {
    const outcome = await useBackend().unsubscribe(message.id)
    ui.toast(
      {
        done: 'The sender accepted your request to unsubscribe',
        opened: 'Finish unsubscribing in the page that opened',
        draft: 'Send this message to unsubscribe',
      }[outcome],
    )
  } catch (error) {
    ui.reportError(error)
  } finally {
    busy.value = false
    confirming.value = false
  }
}

/** A reply that takes the whole pane also takes the focus from what it hides. */
watch(
  () => panes.short && compose.docked,
  (whole) => {
    const held = document.activeElement
    if (!whole || !held || held === pane.value || held.closest('[role=region]')) return
    if (pane.value?.contains(held)) compose.recalled = true
  },
  { flush: 'post' },
)

// Later than the reply and the AI panel, which know a better place when they close.
onFocusLost(
  () => !!pane.value?.contains(document.activeElement),
  () => void nextTick(() => restoreFocus()),
)

defineExpose({
  snooze: () => toolbar.value?.snooze(),
  categorize: () => toolbar.value?.categorize(),
})
</script>

<template>
  <!-- Takes the focus when what had it is gone. -->
  <main
    ref="pane"
    class="flex min-h-0 min-w-0 flex-1 flex-col bg-surface outline-none"
    aria-label="Reading pane"
    tabindex="-1"
  >
    <!-- Apart from the row below, as a reply can take the place of that. -->
    <div
      v-if="back && !panes.sidebarBeside"
      class="titlebar-inset shrink-0"
      data-tauri-drag-region
    />
    <div
      v-if="back"
      class="flex shrink-0 border-b border-line py-1 pr-2"
      :class="[compose.docked && 'short:hidden', panes.sidebarBeside ? 'pl-2' : 'pl-4']"
      data-tauri-drag-region
    >
      <!-- What is above the list otherwise, in the same places. -->
      <MailboxesButton />
      <Btn variant="ghost" @click="mail.close()"><ArrowLeft aria-hidden="true" />Back to list</Btn>
      <ViewMenu class="ml-auto" />
    </div>
    <Toolbar
      v-if="mail.openId !== null"
      ref="toolbar"
      data-clear="first"
      :class="compose.docked && 'short:hidden'"
      @unsubscribe="confirming = true"
    />
    <div v-else class="h-12 shrink-0" data-tauri-drag-region />

    <div v-if="mail.detailError" class="grid flex-1 place-items-center p-10 text-center">
      <div>
        <p class="font-medium">This conversation could not be opened</p>
        <p class="mt-1 max-w-80 text-ink-3">{{ mail.detailError }}</p>
        <Btn class="mt-4" @click="mail.openId !== null && mail.open(mail.openId)">Try again</Btn>
      </div>
    </div>

    <template v-else-if="detail">
      <div
        class="flex min-h-0 flex-1 flex-col overflow-y-auto"
        :class="compose.docked && 'short:hidden'"
      >
        <header class="shrink-0 border-b border-line px-8 pt-6 pb-4">
          <h1 class="selectable text-xl font-semibold tracking-tight [overflow-wrap:anywhere]">
            {{ detail.summary.subject.trim() || 'No subject' }}
          </h1>
          <p class="mt-1.5 flex items-baseline gap-2 text-ink-2">
            <Dot :color="category?.color ?? null" class="translate-y-px" />
            <span
              >{{ category ? 'In' : 'Not sorted yet.' }}
              <CategoryMenu
                v-slot="{ toggle: choose, attrs }"
                :current="category?.id ?? null"
                :of="[detail.summary.id]"
              >
                <button
                  type="button"
                  class="font-medium hover:underline"
                  :class="category ? 'text-ink' : 'text-accent-ink'"
                  v-bind="attrs"
                  @click="choose"
                >
                  {{ category?.name ?? 'Choose a category' }}
                </button></CategoryMenu
              ><template v-if="category && detail.summary.reason?.text">
                because {{ detail.summary.reason.text }}</template
              ></span
            >
          </p>
        </header>
        <MessageCard
          v-for="m in detail.messages"
          :id="`message-${m.id}`"
          :key="m.id"
          :message="m"
          :expanded="expanded.has(m.id)"
          :only="detail.messages.length === 1"
          @toggle="toggle(m.id)"
        />
        <div
          v-if="!compose.docked"
          data-clear="first"
          class="flex shrink-0 gap-2 px-8 pt-2 pb-10 pl-19"
        >
          <button
            type="button"
            class="field flex min-w-0 flex-1 items-center gap-2 text-left text-ink-3"
            @click="compose.respond('reply')"
          >
            <Reply class="size-4 shrink-0" :stroke-width="1.75" aria-hidden="true" />
            <span class="truncate">{{ replyLabel }}</span>
          </button>
          <Btn v-if="recipients > 1" @click="compose.respond('replyAll')"
            ><ReplyAll aria-hidden="true" />Reply all</Btn
          >
          <Btn @click="compose.respond('forward')"><Forward aria-hidden="true" />Forward</Btn>
        </div>
      </div>
      <Composer v-if="compose.docked" docked />
      <AiPanel v-else-if="ai.isOpen" />
    </template>

    <div v-else-if="mail.openId !== null" class="px-8 pt-8" aria-busy="true">
      <span class="block h-5 w-2/5 rounded bg-active" /><span
        class="mt-4 block h-3 w-1/4 rounded bg-hover"
      />
    </div>

    <div v-else class="grid flex-1 place-items-center p-10 text-center">
      <div class="text-ink-3">
        <p class="text-md font-medium text-ink-2">Select a conversation to read it</p>
        <p
          v-if="settings.values.singleKeyShortcuts"
          class="mt-3 flex items-center justify-center gap-2"
        >
          <Keys keys="J" /><Keys keys="K" /> move through the list
        </p>
        <p class="mt-2 flex items-center justify-center gap-2">
          <Keys keys="Mod+K" /> find any action
        </p>
      </div>
    </div>

    <Modal v-if="confirming" title="Unsubscribe from this list?" @close="confirming = false">
      <p class="px-5 pt-2 text-ink-2">
        Sortwren will ask {{ detail?.summary.participants[0]?.email }} to stop. This tells the
        sender your address is in use, so only do it for lists you recognise.
      </p>
      <div class="flex justify-end gap-2 p-5">
        <Btn @click="confirming = false">Cancel</Btn
        ><Btn variant="primary" :loading="busy" @click="unsubscribe">Unsubscribe</Btn>
      </div>
    </Modal>
  </main>
</template>
