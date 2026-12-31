<script setup lang="ts">
import { Paperclip, Star } from '@lucide/vue'
import { computed } from 'vue'
import { isMac } from '@/lib/commands'
import { listDate, participants } from '@/lib/format'
import type { Category, ThreadSummary } from '@/lib/types'
import Dot from '../ui/Dot.vue'
import Tick from '../ui/Tick.vue'

const props = defineProps<{
  thread: ThreadSummary
  category: Category | null
  open: boolean
  checked: boolean
  selecting: boolean
  compact: boolean
  /** One line instead of three, or of two in compact density. */
  wide: boolean
  /** Only one row is reached with Tab. Arrows move between them. */
  tabStop: boolean
  /** A menu is open for it. */
  menu?: boolean
}>()
const emit = defineEmits<{ open: []; toggle: []; range: [] }>()

/** While selecting, violet means selected, and the open row is neutral. */
const violet = computed(() => props.checked || (props.open && !props.selecting))

function click(event: MouseEvent, tick = event.metaKey || event.ctrlKey) {
  // On a Mac this opens the menu, and WebKit sends the click as well.
  if (isMac && event.ctrlKey) return
  // WebKit does not give the focus to a button that is clicked.
  ;(event.currentTarget as HTMLElement).focus()
  if (event.shiftKey) emit('range')
  else if (tick) emit('toggle')
  else emit('open')
}

const who = computed(() => participants(props.thread.participants))
const subject = computed(() => props.thread.subject.trim() || 'No subject')
const spoken = computed(() =>
  [
    props.thread.unread && 'Unread',
    who.value,
    subject.value,
    listDate(props.thread.lastDate),
    props.category && `in ${props.category.name}`,
    props.thread.favourite && 'favourite',
    props.thread.hasAttachments && 'has attachments',
  ]
    .filter(Boolean)
    .join(', '),
)
</script>

<template>
  <div
    data-row
    :data-selected="violet || undefined"
    :data-open="(open && !violet) || undefined"
    :data-menu="menu || undefined"
    class="group relative h-full border-b border-line pr-3 pl-9 transition-colors"
    :class="[
      violet ? 'bg-selected' : open ? 'bg-active' : 'hover:bg-hover',
      !wide && (compact ? 'py-1.5' : 'py-2.5'),
      menu && 'outline-2 -outline-offset-2 outline-ink-3',
    ]"
  >
    <button
      type="button"
      class="absolute inset-0 outline-offset-[-2px]"
      :tabindex="tabStop ? 0 : -1"
      :aria-label="spoken"
      :aria-current="open || undefined"
      @click="click($event)"
    />

    <!-- The dot turns into a checkbox on hover, when the checkbox has keyboard focus, or while selecting. -->
    <span
      class="absolute top-0 left-0 flex w-9 justify-center"
      :class="wide ? 'h-full items-center' : compact ? 'pt-3' : 'pt-4'"
    >
      <Dot
        :color="category?.color ?? null"
        :class="
          selecting
            ? 'opacity-0'
            : 'group-hover:opacity-0 group-has-[[role=checkbox]:focus-visible]:opacity-0'
        "
      />
    </span>
    <button
      type="button"
      role="checkbox"
      :tabindex="tabStop ? 0 : -1"
      :aria-checked="checked"
      :aria-label="`Select ${subject}`"
      class="absolute left-1.75 grid size-6 place-items-center rounded opacity-0 group-hover:opacity-100 focus-visible:opacity-100"
      :class="[
        wide ? 'inset-y-0 my-auto' : compact ? 'top-1.25' : 'top-2.25',
        selecting && 'opacity-100',
      ]"
      @click="click($event, true)"
    >
      <Tick :state="checked" />
    </button>

    <!-- Every part has its place, also when a row has none of it, so that the columns line up. -->
    <div
      v-if="wide"
      class="pointer-events-none relative flex h-full items-center gap-3"
      aria-hidden="true"
    >
      <span class="flex w-(--sender-width) shrink-0 items-baseline gap-2">
        <span
          class="min-w-0 truncate"
          :class="thread.unread ? 'font-semibold text-ink' : 'text-ink'"
          >{{ who }}</span
        >
        <span v-if="thread.messageCount > 1" class="tabular text-sm text-ink-3">{{
          thread.messageCount
        }}</span>
      </span>
      <span class="min-w-0 flex-1 truncate"
        ><span :class="thread.unread ? 'font-medium text-ink' : 'text-ink-2'">{{ subject }}</span
        ><span v-if="!compact" class="ml-2 text-ink-3">{{ thread.snippet }}</span></span
      >
      <span class="w-[12%] max-w-36 shrink-0 truncate text-sm text-ink-3">{{
        category?.name
      }}</span>
      <span class="flex shrink-0 items-center gap-2 text-sm text-ink-3">
        <span class="size-3.5"
          ><Paperclip v-if="thread.hasAttachments" class="size-3.5" :stroke-width="1.75"
        /></span>
        <span class="size-3.5"
          ><Star v-if="thread.favourite" class="size-3.5 fill-star text-star"
        /></span>
        <time
          class="min-w-22 text-right whitespace-nowrap"
          :datetime="new Date(thread.lastDate).toISOString()"
          :class="thread.unread && 'font-medium text-ink'"
          >{{ listDate(thread.lastDate) }}</time
        >
      </span>
    </div>
    <template v-else>
      <div class="pointer-events-none relative flex items-baseline gap-2" aria-hidden="true">
        <span
          class="min-w-0 truncate"
          :class="thread.unread ? 'font-semibold text-ink' : 'text-ink'"
          >{{ who }}</span
        >
        <span v-if="thread.messageCount > 1" class="tabular text-sm text-ink-3">{{
          thread.messageCount
        }}</span>
        <span class="ml-auto flex shrink-0 items-center gap-1.5 self-center text-sm text-ink-3">
          <Paperclip v-if="thread.hasAttachments" class="size-3.5" :stroke-width="1.75" />
          <time
            :datetime="new Date(thread.lastDate).toISOString()"
            :class="thread.unread && 'font-medium text-ink'"
            >{{ listDate(thread.lastDate) }}</time
          >
        </span>
      </div>
      <div class="pointer-events-none relative flex items-center gap-2" aria-hidden="true">
        <span
          class="min-w-0 flex-1 truncate"
          :class="thread.unread ? 'font-medium text-ink' : 'text-ink-2'"
          >{{ subject }}</span
        >
        <span v-if="compact && category" class="shrink-0 text-sm text-ink-3">{{
          category.name
        }}</span>
        <Star v-if="thread.favourite" class="size-3.5 shrink-0 fill-star text-star" />
      </div>
      <div
        v-if="!compact"
        class="pointer-events-none relative flex items-center gap-3 text-sm text-ink-3"
        aria-hidden="true"
      >
        <span class="min-w-0 flex-1 truncate">{{ thread.snippet }}</span>
        <span v-if="category" class="shrink-0">{{ category.name }}</span>
      </div>
    </template>
  </div>
</template>
