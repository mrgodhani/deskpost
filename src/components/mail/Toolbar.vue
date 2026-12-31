<script setup lang="ts">
import { ChevronDown, ChevronUp, Ellipsis, MailX, Sparkles } from '@lucide/vue'
import { storeToRefs } from 'pinia'
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { COMMANDS, placeOf, type ConversationCommand } from '@/lib/commands'
import { onFocusLost, restoreFocus } from '@/lib/focus'
import { ICONS } from '@/lib/icons'
import { useActions } from '@/stores/actions'
import { useAi } from '@/stores/ai'
import { useCompose } from '@/stores/compose'
import { useMail } from '@/stores/mail'
import IconBtn from '../ui/IconBtn.vue'
import Menu from '../ui/Menu.vue'
import MenuItem from '../ui/MenuItem.vue'
import OfferButton from './OfferButton.vue'

/** Acts on the open conversation. The selected ones have a bar of their own. */
const mail = useMail()
const compose = useCompose()
const ai = useAi()
const actions = useActions()
const { bulk, offered } = storeToRefs(actions)
const emit = defineEmits<{ unsubscribe: [] }>()
const extra = ref(false)
/** Closes a menu that was opened for something else, and gives its focus a place. */
function shut() {
  if (!actions.menuAt('toolbar') && !extra.value) return
  actions.shut('toolbar')
  extra.value = false
  void nextTick(() => restoreFocus())
}
// The whole selection has gone, or another conversation is open.
watch([() => mail.openId, bulk], shut)
onBeforeUnmount(shut)

/** The row knows it before the conversation has loaded. */
const category = computed(() => {
  const open = mail.detail?.summary ?? mail.threads[mail.openIndex]
  return open?.categoryId ?? null
})

/** Below this width the less common actions move into the More menu. */
const TIGHT = 540
const bar = ref<HTMLElement>()
const tight = ref(false)
/** A finger needs larger buttons, which leaves no room for stepping. */
const touch = typeof matchMedia === 'function' && matchMedia('(pointer: coarse)').matches
const canUnsubscribe = computed(() => mail.detail?.messages.some((m) => m.canUnsubscribe))
const more = computed(() => tight.value || !!canUnsubscribe.value)
watch(more, () => (extra.value = false))

/** In the order they have in More. */
const LESS_COMMON: ConversationCommand[] = ['favourite', 'unread', 'junk']
const tucked = computed(() =>
  bulk.value ? [] : LESS_COMMON.flatMap((id) => offered.value.filter((offer) => offer.id === id)),
)
/** What clears the conversation away, and what marks it. */
const groups = computed(() => {
  const shown = offered.value.filter((offer) => !tight.value || !tucked.value.includes(offer))
  return [shown.filter((offer) => !offer.marks), shown.filter((offer) => offer.marks)]
})
/** The buttons that carry a word, and how long they keep it as the pane narrows. */
const WORDS: Partial<Record<ConversationCommand, string>> = {
  archive: '',
  moveToInbox: '',
  categorize: 'toolbar-extra',
}

// Archive turns into Move to Inbox when the mail stays open, and the focus stays in its place.
// Selecting takes some of the buttons to the bar above the list, which leaves only the first.
let held: string | undefined
onFocusLost(
  () => {
    const at = document.activeElement
    if (!at || !bar.value?.contains(at)) return false
    held = at.closest<HTMLElement>('[data-tool]')?.dataset.tool
    return true
  },
  () => {
    const same = held && bar.value?.querySelector<HTMLElement>(`[data-tool=${held}]`)
    ;(same || bar.value?.querySelector('button'))?.focus()
  },
)

let observer: ResizeObserver | undefined
onMounted(() => {
  if (typeof ResizeObserver === 'undefined' || !bar.value) return
  observer = new ResizeObserver(([entry]) => (tight.value = entry!.contentRect.width < TIGHT))
  observer.observe(bar.value)
})
onBeforeUnmount(() => observer?.disconnect())

const first = computed(() => mail.openIndex <= 0)
const last = computed(() => mail.openIndex < 0 || mail.openIndex >= mail.threads.length - 1)

const divider = 'mx-1 h-5 w-px shrink-0 bg-line-strong'
</script>

<template>
  <div
    ref="bar"
    class="toolbar @container flex h-12 shrink-0 items-center border-b border-line px-3"
    :class="tight && 'toolbar-tight'"
    role="toolbar"
    aria-label="Conversation actions"
    data-tauri-drag-region
  >
    <IconBtn :icon="ICONS.reply" command="reply" text="Reply" @click="compose.respond('reply')" />
    <template v-if="!tight">
      <IconBtn :icon="ICONS.replyAll" command="replyAll" @click="compose.respond('replyAll')" />
      <IconBtn :icon="ICONS.forward" command="forward" @click="compose.respond('forward')" />
    </template>
    <span v-if="!tight" :class="divider" />

    <!-- While others are selected, these are in the bar above the list. -->
    <template v-if="!bulk">
      <template v-for="(group, i) in groups" :key="i">
        <OfferButton
          v-for="offer in group"
          :key="offer.id"
          :offer="offer"
          at="toolbar"
          :data-tool="placeOf(offer.id)"
          :text="offer.id in WORDS"
          :text-class="WORDS[offer.id]"
          :current="category"
        />
        <span v-if="!tight" :class="divider" />
      </template>
    </template>

    <IconBtn
      :icon="Sparkles"
      command="askAi"
      text="Ask AI"
      text-class="toolbar-keep"
      :pressed="ai.isOpen"
      :disabled="compose.docked"
      class="aria-pressed:bg-accent-soft aria-pressed:text-accent-ink"
      @click="ai.isOpen ? ai.close() : mail.openId !== null && ai.open(mail.openId)"
    />
    <Menu v-if="more" v-model:open="extra" label="More actions" :width="260">
      <template #trigger="{ toggle, attrs }"
        ><IconBtn :icon="Ellipsis" label="More actions" v-bind="attrs" @click="toggle"
      /></template>
      <template v-if="tight">
        <MenuItem
          :icon="ICONS.replyAll"
          :keys="COMMANDS.replyAll.keys"
          @click="compose.respond('replyAll')"
          >{{ COMMANDS.replyAll.label }}</MenuItem
        >
        <MenuItem
          :icon="ICONS.forward"
          :keys="COMMANDS.forward.keys"
          @click="compose.respond('forward')"
          >{{ COMMANDS.forward.label }}</MenuItem
        >
        <MenuItem
          v-for="offer in tucked"
          :key="offer.id"
          :icon="ICONS[offer.icon]"
          :keys="offer.keys"
          @click="offer.run()"
          >{{ offer.name }}</MenuItem
        >
        <template v-if="touch">
          <MenuItem :icon="ChevronUp" :disabled="first" @click="mail.step(-1)"
            >Previous conversation</MenuItem
          >
          <MenuItem :icon="ChevronDown" :disabled="last" @click="mail.step(1)"
            >Next conversation</MenuItem
          >
        </template>
      </template>
      <MenuItem v-if="canUnsubscribe" :icon="MailX" @click="emit('unsubscribe')"
        >Unsubscribe from this list</MenuItem
      >
    </Menu>
    <span v-if="!(tight && touch)" class="ml-auto flex items-center pl-2">
      <span class="tabular toolbar-extra mr-1 text-sm whitespace-nowrap text-ink-3">{{
        mail.openIndex >= 0
          ? `${mail.openIndex + 1} of ${mail.threads.length}${mail.cursor ? '+' : ''}`
          : ''
      }}</span>
      <IconBtn :icon="ChevronUp" command="previous" :disabled="first" @click="mail.step(-1)" />
      <IconBtn :icon="ChevronDown" command="next" :disabled="last" @click="mail.step(1)" />
    </span>
  </div>
</template>

<style>
/* Labels go before buttons do, so every action stays reachable in a narrow window. */
@container (max-width: 760px) {
  .toolbar .toolbar-extra {
    display: none;
  }
}

@container (max-width: 600px) {
  /* What the sparkle stands for is not known to everyone. */
  .toolbar .toolbar-text:not(.toolbar-keep) {
    display: none;
  }
}

@media (pointer: coarse) {
  .toolbar-tight > button,
  .toolbar-tight > :not([role='menu']) > button:not([role]) {
    min-width: 2.5rem;
    height: 2.5rem;
  }
}
</style>
