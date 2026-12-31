<script setup lang="ts">
import { storeToRefs } from 'pinia'
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import type { ConversationCommand } from '@/lib/commands'
import { onFocusLost } from '@/lib/focus'
import { useActions } from '@/stores/actions'
import { useMail } from '@/stores/mail'
import { usePanes } from '@/stores/panes'
import Tick from '../ui/Tick.vue'
import OfferButton from './OfferButton.vue'

/**
 * Takes the place of the list header while conversations are selected, and acts
 * on all of them. Its box measures the same, so that no row moves.
 */
const mail = useMail()
const panes = usePanes()
const actions = useActions()
const { offered, ready } = storeToRefs(actions)
const root = ref<HTMLElement>()
const tools = ref<HTMLElement>()
const clear = ref<HTMLButtonElement>()
onBeforeUnmount(() => actions.shut('bar'))
/** Its menus are drawn elsewhere, but belong to it. */
const hasFocus = () =>
  actions.menuAt('bar') !== null || !!root.value?.contains(document.activeElement)

/** Only Clear works while the list cannot be shown, so the focus goes there. */
watch(ready, (now) => {
  if (now) return
  const held = hasFocus()
  actions.shut('bar')
  if (held) clear.value?.focus()
})

/** These take turns in one place, which keeps the Tab stop when one turns into the other. */
const PLACE: Partial<Record<ConversationCommand, ConversationCommand>> = {
  moveToInbox: 'archive',
  deleteForGood: 'delete',
  bringBack: 'snooze',
}
const placeOf = (id: ConversationCommand) => PLACE[id] ?? id
/** The actions are one Tab stop: the one used last. Arrows move between them. */
const last = ref<string>('archive')
const stop = computed(() => {
  // Not all of them are offered for every mail.
  const there = offered.value.map((offer) => placeOf(offer.id))
  return there.find((place) => place === last.value) ?? there[0]
})
const tool = (id: ConversationCommand) => ({
  'data-tool': placeOf(id),
  tabindex: stop.value === placeOf(id) ? 0 : -1,
  disabled: !ready.value,
})
function remember(event: FocusEvent) {
  const name = (event.target as Element).closest<HTMLElement>('[data-tool]')?.dataset.tool
  if (name) last.value = name
}
function arrows(event: KeyboardEvent) {
  if (event.metaKey || event.ctrlKey || event.altKey || event.shiftKey) return
  const buttons = [...(tools.value?.querySelectorAll<HTMLElement>('[data-tool]') ?? [])]
  const at = buttons.indexOf(event.target as HTMLElement)
  const to: Record<string, number> = {
    ArrowRight: (at + 1) % buttons.length,
    ArrowLeft: (at - 1 + buttons.length) % buttons.length,
    Home: 0,
    End: buttons.length - 1,
  }
  if (at < 0 || !(event.key in to)) return
  event.preventDefault()
  buttons[to[event.key]!]!.focus()
}

// Bring back turns into Snooze when the mail stays in the list.
onFocusLost(
  () => !!tools.value?.contains(document.activeElement),
  () => tools.value?.querySelector<HTMLElement>('[tabindex="0"]')?.focus(),
)
/** WebKit does not give the focus to a button that is clicked. */
const take = (event: MouseEvent) =>
  (event.target as Element).closest<HTMLElement>('button')?.focus()

/** Words come as the list gets wider: the first action, then those most used. */
const first = 'hidden @min-[340px]:inline'
const more = 'hidden @min-[530px]:inline'
const WORDS: Partial<Record<ConversationCommand, string>> = {
  archive: first,
  moveToInbox: first,
  delete: more,
  deleteForGood: more,
  bringBack: more,
  snooze: more,
  // In one line with the count there is no room for it at first, beside "Move to Inbox".
  categorize: 'hidden @min-[530px]:inline @min-[656px]:hidden @min-[690px]:inline',
}

defineExpose({ hasFocus })
</script>

<template>
  <div
    ref="root"
    class="@container border-b border-line bg-accent-soft px-3"
    :class="panes.wideList ? 'flex items-center pt-2 pb-1.75' : 'pt-3 pb-2.5'"
    data-tauri-drag-region
    @click.capture="take"
    @contextmenu.prevent
  >
    <!-- In one line the actions start where the subjects do. -->
    <div
      class="flex items-center"
      :class="panes.wideList ? 'mr-3 h-8 min-w-[calc(var(--sender-width)+1.5rem)] shrink-0' : 'h-9'"
      data-tauri-drag-region
    >
      <!-- In line with the checkboxes and the names in the rows. -->
      <button
        type="button"
        role="checkbox"
        :aria-checked="mail.allChecked ? 'true' : 'mixed'"
        aria-label="Select all shown"
        data-tip="Select all shown"
        :disabled="!ready"
        class="mr-1.25 -ml-1.25 grid size-6 shrink-0 place-items-center rounded disabled:opacity-40"
        @click="mail.toggleAll()"
      >
        <Tick :state="mail.allChecked || 'mixed'" />
      </button>
      <p class="tabular truncate font-semibold text-accent-ink">
        {{ mail.checked.size.toLocaleString() }} selected
      </p>
      <!-- In line with the times in the rows, or in one line clear of the first action. -->
      <button
        ref="clear"
        type="button"
        class="ml-auto h-7 rounded-md px-2 text-sm font-medium text-accent-ink hover:bg-hover"
        :class="!panes.wideList && '-mr-2'"
        @click="mail.checked = new Set()"
      >
        Clear
      </button>
    </div>

    <!-- All of it fits from the narrowest list up. Only zooming far in makes it scroll. -->
    <div
      ref="tools"
      role="toolbar"
      aria-label="Actions for selected conversations"
      class="flex h-8 items-center [scrollbar-width:none] @max-[233px]:overflow-x-auto @max-[233px]:[&_button]:-outline-offset-2"
      :class="panes.wideList ? '-ml-2 min-w-0' : 'mt-1.5 -ml-2.5'"
      @keydown="arrows"
      @focusin="remember"
    >
      <template v-for="offer in offered" :key="offer.id">
        <span v-if="offer.id === 'favourite'" class="mx-1 h-5 w-px shrink-0 bg-ink-3/50" />
        <OfferButton
          :offer="offer"
          at="bar"
          :text="offer.id in WORDS"
          :text-class="WORDS[offer.id]"
          v-bind="tool(offer.id)"
        />
      </template>
    </div>
  </div>
</template>
