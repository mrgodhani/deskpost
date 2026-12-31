<script setup lang="ts">
import {
  Archive,
  ArchiveRestore,
  Clock,
  Inbox,
  MailOpen,
  MailWarning,
  OctagonAlert,
  Star,
  Tag,
  Trash2,
  Undo2,
} from '@lucide/vue'
import { storeToRefs } from 'pinia'
import { computed, ref, shallowRef, watch } from 'vue'
import { onFocusLost } from '@/lib/focus'
import { useActions } from '@/stores/actions'
import { useMail } from '@/stores/mail'
import { usePanes } from '@/stores/panes'
import IconBtn from '../ui/IconBtn.vue'
import Tick from '../ui/Tick.vue'
import CategoryMenu from './CategoryMenu.vue'
import TimeMenu from './TimeMenu.vue'

/**
 * Takes the place of the list header while conversations are selected, and acts
 * on all of them. Its box measures the same, so that no row moves.
 */
const mail = useMail()
const panes = usePanes()
const actions = useActions()
const { favourite, unread, offered, ready } = storeToRefs(actions)
const root = ref<HTMLElement>()
const tools = ref<HTMLElement>()
const clear = ref<HTMLButtonElement>()
const snoozing = ref(false)
const sorting = ref(false)
/** What the menu was opened for. Some of it can leave the list meanwhile. */
const toSnooze = shallowRef<number[]>([])
watch(snoozing, (open) => open && (toSnooze.value = mail.targets), { flush: 'sync' })

/** Only Clear works while the list cannot be shown, so the focus goes there. */
watch(ready, (now) => {
  if (now) return
  const held = snoozing.value || sorting.value || root.value?.contains(document.activeElement)
  snoozing.value = sorting.value = false
  if (held) clear.value?.focus()
})

/** The actions are one Tab stop: the one used last. Arrows move between them. */
const last = ref('first')
const stop = computed(() => {
  const { archive, moveToInbox, junk, snooze, bringBack } = offered.value
  // Not all of them are offered for every mail.
  const there: Record<string, boolean> = {
    first: archive || moveToInbox,
    junk,
    later: snooze || bringBack || snoozing.value,
  }
  if (there[last.value] ?? true) return last.value
  return there.first ? 'first' : 'delete'
})
const tool = (name: string) => ({
  'data-tool': name,
  tabindex: stop.value === name ? 0 : -1,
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

/** Labels come as the list gets wider: the first action, then those most used. */
const first = 'hidden @min-[340px]:inline'
const more = 'hidden @min-[530px]:inline'
/** In one line with the count there is no room for this one at first, beside "Move to Inbox". */
const final = 'hidden @min-[530px]:inline @min-[656px]:hidden @min-[690px]:inline'

defineExpose({
  /** Its menus are drawn elsewhere, but belong to it. */
  hasFocus: () => snoozing.value || sorting.value || !!root.value?.contains(document.activeElement),
  snooze: () => {
    sorting.value = false
    snoozing.value = true
  },
  categorize: () => {
    snoozing.value = false
    sorting.value = true
  },
})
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
      <IconBtn
        v-if="offered.moveToInbox"
        :icon="offered.deleteForGood ? Inbox : ArchiveRestore"
        label="Move to Inbox"
        text="Move to Inbox"
        :text-class="first"
        v-bind="tool('first')"
        @click="mail.apply({ type: 'moveToInbox' })"
      />
      <IconBtn
        v-else-if="offered.archive"
        :icon="Archive"
        command="archive"
        text="Archive"
        :text-class="first"
        v-bind="tool('first')"
        @click="mail.apply({ type: 'archive' })"
      />
      <IconBtn
        v-if="offered.deleteForGood"
        :icon="Trash2"
        label="Delete for good"
        text="Delete for good"
        :text-class="more"
        class="text-danger"
        v-bind="tool('delete')"
        @click="mail.askForGood()"
      />
      <IconBtn
        v-else
        :icon="Trash2"
        command="delete"
        text="Delete"
        :text-class="more"
        v-bind="tool('delete')"
        @click="mail.apply({ type: 'delete' })"
      />
      <IconBtn
        v-if="offered.junk"
        :icon="OctagonAlert"
        command="junk"
        v-bind="tool('junk')"
        @click="mail.apply({ type: 'junk' })"
      />
      <IconBtn
        v-if="offered.bringBack && !snoozing"
        :icon="Undo2"
        label="Bring back now"
        text="Bring back"
        :text-class="more"
        v-bind="tool('later')"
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
        <IconBtn
          :icon="Clock"
          command="snooze"
          text="Snooze"
          :text-class="more"
          v-bind="{ ...attrs, ...tool('later') }"
          @click="toggle"
        />
      </TimeMenu>
      <span class="mx-1 h-5 w-px shrink-0 bg-ink-3/50" />
      <IconBtn
        :icon="Star"
        command="favourite"
        :label="favourite ? 'Remove from Favourites' : 'Favourite'"
        :pressed="favourite"
        :class="favourite && '[&_svg]:fill-star [&_svg]:text-star'"
        v-bind="tool('star')"
        @click="actions.flipFavourite()"
      />
      <IconBtn
        :icon="unread ? MailOpen : MailWarning"
        command="unread"
        :label="unread ? 'Mark as read' : 'Mark as unread'"
        v-bind="tool('read')"
        @click="actions.flipUnread()"
      />
      <CategoryMenu v-slot="{ toggle, attrs }" v-model:open="sorting" :current="null" bulk>
        <IconBtn
          :icon="Tag"
          command="categorize"
          text="Category"
          :text-class="final"
          v-bind="{ ...attrs, ...tool('sort') }"
          @click="toggle"
        />
      </CategoryMenu>
    </div>
  </div>
</template>
