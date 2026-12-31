<script setup lang="ts">
import {
  Archive,
  ArchiveRestore,
  ChevronDown,
  ChevronUp,
  Clock,
  Ellipsis,
  Forward,
  Inbox,
  MailOpen,
  MailWarning,
  MailX,
  OctagonAlert,
  Reply,
  ReplyAll,
  Sparkles,
  Star,
  Tag,
  Trash2,
  Undo2,
} from '@lucide/vue'
import { storeToRefs } from 'pinia'
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, watch } from 'vue'
import { onFocusLost, restoreFocus } from '@/lib/focus'
import { useActions } from '@/stores/actions'
import { useAi } from '@/stores/ai'
import { useCompose } from '@/stores/compose'
import { useMail } from '@/stores/mail'
import IconBtn from '../ui/IconBtn.vue'
import Menu from '../ui/Menu.vue'
import MenuItem from '../ui/MenuItem.vue'
import CategoryMenu from './CategoryMenu.vue'
import TimeMenu from './TimeMenu.vue'

/** Acts on the open conversation. The selected ones have a bar of their own. */
const mail = useMail()
const compose = useCompose()
const ai = useAi()
const actions = useActions()
const { bulk, favourite, unread, offered } = storeToRefs(actions)
const emit = defineEmits<{ unsubscribe: [] }>()
const snoozing = ref(false)
const sorting = ref(false)
const extra = ref(false)
/** What the menu was opened for. Some of it can leave the list meanwhile. */
const toSnooze = shallowRef<number[]>([])
watch(snoozing, (open) => open && (toSnooze.value = mail.targets), { flush: 'sync' })
/** Closes a menu that was opened for something else, and gives its focus a place. */
function shut() {
  if (!snoozing.value && !sorting.value && !extra.value) return
  snoozing.value = sorting.value = extra.value = false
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

// Selecting takes some of the buttons to the bar above the list.
onFocusLost(
  () => !!bar.value?.contains(document.activeElement),
  () => bar.value?.querySelector('button')?.focus(),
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

defineExpose({
  snooze: () => (snoozing.value = true),
  categorize: () => (sorting.value = true),
})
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
    <IconBtn :icon="Reply" command="reply" text="Reply" @click="compose.respond('reply')" />
    <template v-if="!tight">
      <IconBtn :icon="ReplyAll" command="replyAll" @click="compose.respond('replyAll')" />
      <IconBtn :icon="Forward" command="forward" @click="compose.respond('forward')" />
    </template>
    <span v-if="!tight" :class="divider" />

    <!-- While others are selected, these are in the bar above the list. -->
    <template v-if="!bulk">
      <IconBtn
        v-if="offered.moveToInbox"
        :icon="offered.deleteForGood ? Inbox : ArchiveRestore"
        label="Move to Inbox"
        text="Move to Inbox"
        @click="mail.apply({ type: 'moveToInbox' })"
      />
      <IconBtn
        v-else-if="offered.archive"
        :icon="Archive"
        command="archive"
        text="Archive"
        @click="mail.apply({ type: 'archive' })"
      />
      <IconBtn
        v-if="offered.deleteForGood"
        :icon="Trash2"
        label="Delete for good"
        class="text-danger"
        @click="mail.askForGood()"
      />
      <IconBtn v-else :icon="Trash2" command="delete" @click="mail.apply({ type: 'delete' })" />
      <IconBtn
        v-if="offered.junk && !tight"
        :icon="OctagonAlert"
        command="junk"
        @click="mail.apply({ type: 'junk' })"
      />
      <IconBtn
        v-if="offered.bringBack && !snoozing"
        :icon="Undo2"
        label="Bring back now"
        @click="mail.apply({ type: 'unsnooze' })"
      />
      <TimeMenu
        v-else-if="offered.snooze || snoozing"
        v-slot="{ toggle, attrs }"
        v-model:open="snoozing"
        label="Snooze until"
        action="Snooze"
        note="Returns while Sortwren is open, or the next time you open it."
        @pick="mail.apply({ type: 'snooze', until: $event }, { ids: toSnooze })"
      >
        <IconBtn :icon="Clock" command="snooze" v-bind="attrs" @click="toggle" />
      </TimeMenu>
      <span v-if="!tight" :class="divider" />

      <IconBtn
        v-if="!tight"
        :icon="Star"
        command="favourite"
        :label="favourite ? 'Remove from Favourites' : 'Favourite'"
        :pressed="favourite"
        :class="favourite && '[&_svg]:fill-star [&_svg]:text-star'"
        @click="actions.flipFavourite()"
      />
      <IconBtn
        v-if="!tight"
        :icon="unread ? MailOpen : MailWarning"
        command="unread"
        :label="unread ? 'Mark as read' : 'Mark as unread'"
        @click="actions.flipUnread()"
      />
      <CategoryMenu v-slot="{ toggle, attrs }" v-model:open="sorting" :current="category">
        <IconBtn
          :icon="Tag"
          command="categorize"
          text="Category"
          text-class="toolbar-extra"
          v-bind="attrs"
          @click="toggle"
        />
      </CategoryMenu>
      <span v-if="!tight" :class="divider" />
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
        <MenuItem :icon="ReplyAll" keys="A" @click="compose.respond('replyAll')"
          >Reply all</MenuItem
        >
        <MenuItem :icon="Forward" keys="F" @click="compose.respond('forward')">Forward</MenuItem>
        <MenuItem v-if="!bulk" :icon="Star" keys="S" @click="actions.flipFavourite()">{{
          favourite ? 'Remove from Favourites' : 'Favourite'
        }}</MenuItem>
        <MenuItem
          v-if="!bulk"
          :icon="unread ? MailOpen : MailWarning"
          keys="U"
          @click="actions.flipUnread()"
          >{{ unread ? 'Mark as read' : 'Mark as unread' }}</MenuItem
        >
        <MenuItem
          v-if="!bulk && offered.junk"
          :icon="OctagonAlert"
          keys="!"
          @click="mail.apply({ type: 'junk' })"
          >Mark as junk</MenuItem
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
