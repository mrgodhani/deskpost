<script setup lang="ts">
import { observeElementOffset, useVirtualizer } from '@tanstack/vue-virtual'
import { Search, X } from '@lucide/vue'
import { computed, nextTick, onBeforeUnmount, onUpdated, ref, watch } from 'vue'
import { isFocusFree, onFocusLost, restoreFocus } from '@/lib/focus'
import { rowHeight as heightOf } from '@/lib/panes'
import { useMail, type Place } from '@/stores/mail'
import { usePanes } from '@/stores/panes'
import { useActions } from '@/stores/actions'
import { useSettings } from '@/stores/settings'
import { useUi } from '@/stores/ui'
import Btn from '../ui/Btn.vue'
import MailboxesButton from './MailboxesButton.vue'
import RowMenu from './RowMenu.vue'
import SelectionBar from './SelectionBar.vue'
import ThreadRow from './ThreadRow.vue'
import UnreadFilter from './UnreadFilter.vue'
import ViewMenu from './ViewMenu.vue'

const props = defineProps<{
  /** The open conversation has the place of the list, which is off screen. */
  covered?: boolean
}>()
const mail = useMail()
const actions = useActions()
const settings = useSettings()
const panes = usePanes()
const ui = useUi()
const section = ref<HTMLElement>()
const scroller = ref<HTMLElement>()
const searchBox = ref<HTMLInputElement>()
const bar = ref<InstanceType<typeof SelectionBar>>()
const filter = ref<InstanceType<typeof UnreadFilter>>()
const menu = ref<InstanceType<typeof RowMenu>>()
const text = ref(mail.search)
let timer: ReturnType<typeof setTimeout> | undefined

const TITLES: Record<Place, string> = {
  inbox: 'Inbox',
  favourites: 'Favourites',
  snoozed: 'Snoozed',
  drafts: 'Drafts',
  scheduled: 'Outbox',
  sent: 'Sent',
  archive: 'Archive',
  junk: 'Junk',
  trash: 'Trash',
}
const title = computed(() => {
  if (mail.search) return 'Search results'
  return (mail.categoryId && mail.categoryById.get(mail.categoryId)?.name) || TITLES[mail.place]
})

/** Without the sidebar, the header and the bar in its place are where macOS has its buttons. */
const corner = computed(() => !panes.sidebarBeside && 'titlebar-inset')

/** The line is on the side of the reading pane. */
const AT = {
  right: 'shrink-0 border-r',
  below: 'h-(--list-height) shrink-0 border-b',
  turns: 'min-h-0 flex-1',
}

const compact = computed(() => settings.values.density === 'compact')
/** Wide enough for one line. The width decides, not the chosen layout. */
const wide = computed(() => panes.wideList)
/** Close together, so that "Newsletters" fits beside Mailboxes in the narrowest list. */
const tight = computed(() => !wide.value && !panes.sidebarBeside)
const rowHeight = computed(() => heightOf(wide.value, compact.value))
/**
 * A list that gets higher at its end scrolls back, and says that before it says its new height. In
 * between, the last rows would be let go, and the focus with them.
 */
const observeOffset: typeof observeElementOffset = (instance, tell) =>
  observeElementOffset(instance, (offset, scrolling) => {
    const box = scroller.value
    if (box) instance.scrollRect = { width: box.offsetWidth, height: box.offsetHeight }
    tell(offset, scrolling)
  })
const list = useVirtualizer<HTMLElement, Element>(
  computed(() => ({
    count: mail.threads.length,
    getScrollElement: () => scroller.value ?? null,
    estimateSize: () => rowHeight.value,
    getItemKey: (i: number) => mail.threads[i]?.id ?? i,
    overscan: 8,
    observeElementOffset: observeOffset,
  })),
)
const rows = computed(() => list.value.getVirtualItems())

watch(rows, (now) => {
  const last = now.at(-1)
  if (last && last.index > mail.threads.length - 12) void mail.loadMore()
})
/**
 * Where the open conversation is in the list, or was before it left. After a visit to Settings one
 * is open from the start.
 */
let place = Math.max(0, mail.openIndex)
watch(
  () => mail.openIndex,
  (i) => {
    if (i < 0) return
    place = i
    // Where they take turns, the list is about to leave the screen, and cannot be measured.
    if (panes.reading !== 'turns') list.value.scrollToIndex(i, { align: 'auto' })
  },
)
watch(
  () => [mail.place, mail.categoryId, mail.accountId],
  () => scroller.value?.scrollTo({ top: 0 }),
)
watch(
  () => mail.search,
  (now) => (text.value = now),
)

function type() {
  clearTimeout(timer)
  timer = setTimeout(() => mail.filter({ search: text.value }), 160)
}

function clear() {
  clearTimeout(timer)
  text.value = ''
  mail.filter({ search: '' })
}

/** What a screen reader hears about the selection. */
const said = ref('')
let quiet: ReturnType<typeof setTimeout> | undefined
watch(
  () => mail.checked.size,
  (n) => {
    clearTimeout(quiet)
    said.value = n ? `${n.toLocaleString()} selected` : 'Selection cleared'
    // Long enough to be read out, and gone before anyone comes across it.
    if (!n) quiet = setTimeout(() => (said.value = ''), 2000)
  },
)
onBeforeUnmount(() => clearTimeout(quiet))

/** The row that last had the focus, until another one is opened. */
const lastRow = ref<number | null>(null)
watch(
  () => mail.openId,
  (id) => id !== null && (lastRow.value = null),
)
/** The row that Tab stops on: that one, or else the open one, or the first one in view. */
const tabStop = computed(() => {
  const last = rows.value.find((r) => r.key === lastRow.value)
  if (last) return last.index
  if (rows.value.some((r) => r.index === mail.openIndex)) return mail.openIndex
  const top = list.value.scrollOffset ?? 0
  return (rows.value.find((r) => r.end > top) ?? rows.value[0])?.index
})

/** Focus that is on a row, or nowhere, goes with the conversation that is opened. */
watch(
  () => mail.openId,
  async (id) => {
    const follows = () => {
      const active = document.activeElement
      return !active || active === document.body || !!active.closest('[data-row]')
    }
    if (!follows()) return
    await nextTick()
    if (id === null) return restoreFocus()
    const current = () => scroller.value?.querySelector<HTMLElement>('[aria-current=true]')
    // A row far away is drawn only after the list has scrolled to it.
    if (!current()) await new Promise(requestAnimationFrame)
    if (follows()) current()?.focus({ preventScroll: true })
  },
)

const rowButton = (id: number) =>
  scroller.value?.querySelector<HTMLElement>(`[data-id="${id}"] [data-row] > button`)
const focusedId = () => {
  const item = document.activeElement?.closest<HTMLElement>('#conversations [data-id]')
  return item ? Number(item.dataset.id) : null
}

/** Scrolls no further than it takes to show the whole row, and gives it the focus. */
async function focusRow(at: number, free: () => boolean = () => true) {
  const id = mail.threads[at]?.id
  const box = scroller.value
  if (id === undefined || !box) return
  const top = at * rowHeight.value
  const least = top + rowHeight.value - box.clientHeight
  if (top < box.scrollTop) box.scrollTop = top
  else if (least > box.scrollTop) box.scrollTop = least
  // A row far away is drawn only after the list has scrolled to it.
  for (let frame = 0; !rowButton(id) && frame < 5; frame++) await new Promise(requestAnimationFrame)
  if (free()) rowButton(id)?.focus({ preventScroll: true })
}

/**
 * Where the list and the message take turns, the focus goes along.
 * The list is back where it was, with the row of the message in view.
 * When only the layout changes, the focus moves only if what had it is off screen.
 * The place is kept in rows, as they can change their height, also while the list is off screen.
 */
let scrolled = 0
let coveredBy: number | null = null
/**
 * The row with the focus, or else the open one, if it was in view when the list was last drawn.
 * After a resize of the window the box can already have its new height, and the virtualiser still
 * has the last one. A box that grew at its end has scrolled back too, so then the new one counts.
 */
function rowInView(height: number) {
  const id = focusedId()
  const at = id === null ? mail.openIndex : mail.threads.findIndex((t) => t.id === id)
  const box = scroller.value
  if (at < 0 || !box) return null
  const room = Math.max(list.value.scrollRect?.height ?? 0, box.clientHeight)
  const top = at * height - box.scrollTop
  // The focus would be lost with its row, so a part of that one is enough.
  const part = id === null ? 0 : height - 1
  return top >= -part && top + height <= room + part ? at : null
}
let inView: number | null = null
/** Which list is shown. A place in one means nothing in another. */
const shown = () =>
  [mail.place, mail.accountId, mail.categoryId, mail.unreadOnly, mail.search].join('\n')
let scrolledIn = props.covered ? shown() : ''
/** The first row in view stays the first one. */
const offset = () => Math.round(scrolled * rowHeight.value)
/** Rows of another height. Drawn where the list is about to be, so that the focus keeps its row. */
function measureRows() {
  const height = rowHeight.value
  const room = scroller.value?.clientHeight ?? 0
  const least = inView === null ? 0 : (inView + 1) * height - room
  list.value.scrollOffset = Math.max(offset(), least)
  list.value.measure()
}
const layout = [() => props.covered, () => panes.reading, rowHeight, () => panes.listRoom] as const
watch(layout, async (now, old) => {
  const [covered, at, height] = now
  const [was, before, oldHeight] = old
  // Asked while the list and its rows still have their old height.
  if (!was) {
    scrolled = (scroller.value?.scrollTop ?? 0) / oldHeight
    inView = rowInView(oldHeight)
  }
  if (covered && !was) {
    scrolledIn = shown()
    coveredBy = mail.openId
  }
  if (height !== oldHeight) measureRows()
  // All and Unread move to the other side of the search, and are made again there.
  const pressed = filter.value?.focused()
  // So does View, which is also beside "Back to list". It has the focus after a choice in its menu.
  const viewing =
    (at !== before || height !== oldHeight) &&
    !!document.activeElement?.closest('[aria-label=View]')
  const had = !isFocusFree()
  // A list that loads from the start, such as after a click on its mailbox, begins at the top.
  // Asked before anything waits, as its first rows can be there soon after.
  const same = scrolledIn === shown() && mail.threads.length > 0
  await nextTick()
  if (pressed !== undefined) filter.value?.focus(pressed)
  const pane = document.querySelector<HTMLElement>('main')
  const within = (el?: Element | null) => !!el?.contains(document.activeElement)
  // Without one on screen, the pane that is shown gets the focus below.
  if (viewing)
    (covered ? pane : section.value)?.querySelector<HTMLElement>('button[aria-label=View]')?.focus()
  if (covered) {
    if (!was && (isFocusFree() || within(section.value))) pane?.focus()
    return
  }
  const beside = at !== 'turns'
  // With its button gone, the reading pane may have left the focus on the list as a whole.
  const free = () =>
    isFocusFree() ||
    (!beside && (within(pane) || (was && document.activeElement === section.value)))
  if (was) {
    if (scroller.value) scroller.value.scrollTop = same ? offset() : 0
    if (!same) place = 0
    const row = mail.openIndex >= 0 ? mail.openIndex : Math.min(place, mail.threads.length - 1)
    if (!beside) {
      await focusRow(row, free)
      // No row is left, or none is there yet.
      if (isFocusFree() || within(pane)) section.value?.focus()
      return
    }
    // The message is still there, and may have a reply that is being written.
    if (mail.openId !== coveredBy || inView !== null) void focusRow(row, () => false)
    if (free()) pane?.focus()
  } else {
    if (height !== oldHeight && scroller.value) scroller.value.scrollTop = offset()
    // The list can be lower now, by the layout, the window or the line under it.
    if (inView !== null) void focusRow(inView, () => false)
    if (at === before || !had || !free()) return
    await focusRow(tabStop.value ?? 0, free)
    if (free()) section.value?.focus()
  }
})

/** Where they take turns, there is no pane beside the list to open a row into. */
const ticking = computed(() => panes.reading === 'turns' && mail.checked.size > 0)
const pick = (id: number) => (ticking.value ? mail.toggle(id) : void mail.open(id))

/** Moves the focus and opens nothing. Returns where it goes. */
function move(by: 1 | -1) {
  const from = mail.threads.findIndex((t) => t.id === focusedId())
  const at =
    from < 0 ? (tabStop.value ?? 0) : Math.min(mail.threads.length - 1, Math.max(0, from + by))
  if (at > mail.threads.length - 8) void mail.loadMore()
  void focusRow(at)
  return mail.threads[at]?.id
}

/** The row that takes the place of the first one that left, or the last row. */
let successor: number | null = null
watch(
  () => mail.threads,
  (now, before) => {
    const still = new Set(now.map((t) => t.id))
    const gap = before.findIndex((t) => !still.has(t.id))
    if (gap < 0) return
    const id = before.slice(gap).find((t) => still.has(t.id))?.id
    const at = id === undefined ? now.length - 1 : now.findIndex((t) => t.id === id)
    successor = at < 0 ? null : at
  },
)

/** For when the control that had the focus is gone: a row, the header or the bar. */
function refocus() {
  // It may have to scroll first, and takes the focus once the row is drawn.
  if (successor !== null && !mail.listError) return void focusRow(successor, isFocusFree)
  if (mail.listError) scroller.value?.querySelector('button')?.focus()
  else {
    const top = scroller.value?.scrollTop ?? 0
    const first = rows.value.find((r) => r.end > top)
    const last = mail.lastToggled === null ? null : rowButton(mail.lastToggled)
    const row = last ?? (first && rowButton(Number(first.key)))
    row?.focus({ preventScroll: true })
  }
  restoreFocus()
}
let wasInBar = false
onFocusLost(
  () => {
    const inBar = !!bar.value?.hasFocus()
    wasInBar ||= inBar
    return inBar || !!section.value?.contains(document.activeElement)
  },
  // A bar that is still there sees to its own buttons.
  () => props.covered || (wasInBar && bar.value) || refocus(),
)
onUpdated(() => {
  successor = null
  wasInBar = false
})

async function retry() {
  await mail.retry()
  await nextTick()
  // The button cannot hold the focus while it loads.
  if (isFocusFree()) refocus()
}

/** Opens the menu at the pointer, or under the row when a key asked for it. */
function showMenu(event: MouseEvent | KeyboardEvent) {
  const item = (event.target as Element).closest('li')
  if (!item) return
  event.preventDefault()
  const box = item.getBoundingClientRect()
  menu.value?.show(
    Number(item.dataset.id),
    'clientX' in event
      ? { x: event.clientX, y: event.clientY }
      : { x: box.left + 36, y: box.bottom },
  )
}

/** After a menu: its row, or the one that has taken its place. */
function focusAfterMenu(id: number, at: number) {
  rowButton(id)?.focus({ preventScroll: true })
  void nextTick(async () => {
    if (!isFocusFree()) return
    if (mail.listError) return refocus()
    if (!props.covered) await focusRow(Math.min(at, mail.threads.length - 1), isFocusFree)
    restoreFocus()
  })
}

function keys(event: KeyboardEvent) {
  // A Mac has no key for the menu, and does not send the event for this one.
  if (event.key === 'ContextMenu' || (event.key === 'F10' && event.shiftKey)) showMenu(event)
  else if (event.key === ' ') space(event)
  else arrows(event)
}

/** While selecting, Space selects the row instead of pressing it. */
function space(event: KeyboardEvent) {
  const id = focusedId()
  if (!mail.checked.size || event.shiftKey || event.metaKey || event.ctrlKey || event.altKey) return
  if (id === null || (event.target as Element).matches('[role=checkbox]')) return
  event.preventDefault()
  if (!event.repeat) mail.toggle(id)
}

function arrows(event: KeyboardEvent) {
  const by = ({ ArrowDown: 1, ArrowUp: -1 } as Record<string, 1 | -1>)[event.key]
  const item = (event.target as Element).closest<HTMLElement>('li')
  const mod = event.metaKey || event.ctrlKey
  if (!by || !item || event.altKey || (mod && event.shiftKey)) return
  event.preventDefault()
  if (event.shiftKey) {
    const next = move(by)
    return mail.check([Number(item.dataset.id), ...(next === undefined ? [] : [next])])
  }
  // While selecting, with the key held, or where the message would take the place of the list,
  // nothing is opened and so nothing is read.
  if (mod || mail.checked.size || panes.reading === 'turns') return void move(by)
  const at = Number(item.getAttribute('aria-posinset')) - 1 + by
  const next = mail.threads[at]
  if (next) void mail.open(next.id)
  if (at > mail.threads.length - 8) void mail.loadMore()
}

/** A click takes the focus before it is heard, and a range can start at the row that had it. */
let before: number | null = null
const pointerDown = () => void (before = focusedId())
const clicked = () => void (before = null)
const range = (id: number) => mail.checkTo(id, before)

function focusIn() {
  actions.focusedRow = lastRow.value = focusedId()
}
function focusOut(event: FocusEvent) {
  const to = event.relatedTarget
  if (!(to instanceof Element && to.closest('dialog'))) actions.focusedRow = null
}

const empty = computed(() => {
  if (mail.search)
    return {
      title: 'Nothing matches that search',
      body: 'Try a name, a word from the subject, or from:name. Search covers mail saved on this computer.',
    }
  if (mail.unreadOnly)
    return { title: 'No unread mail here', body: 'Everything in this list has been read.' }
  if (mail.categoryId)
    return {
      title: `No mail in ${title.value}`,
      body: 'New mail that fits this category will appear here.',
    }
  const keys = settings.values.singleKeyShortcuts
  const messages: Partial<Record<Place, { title: string; body: string }>> = {
    inbox: { title: 'Inbox is clear', body: 'New mail will appear here, already sorted.' },
    favourites: {
      title: 'No favourites yet',
      body: keys ? 'Press S on a conversation to keep it here.' : 'Favourites are kept here.',
    },
    snoozed: {
      title: 'Nothing snoozed',
      body: `${keys ? 'Press H on' : 'Snooze'} a conversation to bring it back later. Sortwren must be open for it to return on time.`,
    },
    sent: { title: 'No sent mail', body: 'Messages you send will appear here.' },
  }
  return messages[mail.place] ?? { title: `${title.value} is empty`, body: '' }
})

function focusSearch() {
  // WebKit does not move focus on select() alone.
  searchBox.value?.focus()
  searchBox.value?.select()
}
defineExpose({
  focusSearch,
  focusedId,
  /** Whether a row or the bar has it, and not a field in the header. */
  hasFocus: () => focusedId() !== null || !!bar.value?.hasFocus(),
  move,
  snooze: () => bar.value?.snooze(),
  categorize: () => bar.value?.categorize(),
})
</script>

<template>
  <section
    id="conversations"
    ref="section"
    tabindex="-1"
    class="flex outline-none w-(--list-width) flex-col border-line bg-surface"
    :class="AT[panes.reading]"
    aria-label="Conversations"
  >
    <SelectionBar v-if="mail.checked.size" ref="bar" :class="corner" />
    <header
      v-else
      class="border-b border-line px-3"
      :class="[wide ? 'flex items-center gap-3 pt-2 pb-1.75' : 'pt-3 pb-2.5', corner]"
      data-tauri-drag-region
    >
      <!-- In a wide list the search starts where the subjects do, unless the title is longer. -->
      <div
        class="flex items-center pl-1"
        :class="[
          wide ? 'h-8 min-w-[calc(var(--sender-width)+1.5rem)]' : 'h-9',
          tight ? 'gap-1.5' : 'gap-2',
        ]"
        data-tauri-drag-region
      >
        <MailboxesButton />
        <h1
          class="truncate text-lg font-semibold tracking-tight"
          :class="!wide && '-mr-1'"
          :title="title"
        >
          {{ title }}
        </h1>
        <template v-if="!wide">
          <UnreadFilter ref="filter" :tight="tight" />
          <ViewMenu class="-mr-1 -ml-1.5" />
        </template>
      </div>
      <div class="relative" :class="wide ? 'w-80 min-w-40' : 'mt-1.5'">
        <Search
          class="pointer-events-none absolute top-2 left-2.5 size-4 text-ink-3"
          :stroke-width="1.75"
          aria-hidden="true"
        />
        <input
          ref="searchBox"
          v-model="text"
          type="text"
          role="searchbox"
          class="field pr-8 pl-8.5"
          placeholder="Search mail"
          aria-label="Search mail"
          spellcheck="false"
          @input="type"
          @keydown.esc.stop="text ? clear() : searchBox?.blur()"
        />
        <button
          v-if="text"
          type="button"
          aria-label="Clear search"
          class="absolute top-1 right-1 grid size-6 place-items-center rounded text-ink-3 hover:bg-hover hover:text-ink"
          @click="clear"
        >
          <X class="size-3.5" aria-hidden="true" />
        </button>
      </div>
      <template v-if="wide">
        <UnreadFilter ref="filter" />
        <ViewMenu class="-mr-1" />
      </template>
    </header>

    <!-- Outside the bar, because a region that arrives already filled is often not read out. -->
    <p class="sr-only" role="status">{{ said }}</p>

    <div ref="scroller" class="min-h-0 flex-1 overflow-y-auto" :aria-busy="mail.loading">
      <div v-if="mail.listError" class="px-6 py-14 text-center">
        <p class="font-medium">The list could not be loaded</p>
        <p class="mt-1 text-ink-3">{{ mail.listError }}</p>
        <Btn class="mt-4" :loading="mail.loading" @click="retry">Try again</Btn>
      </div>
      <div v-else-if="mail.loading && !mail.threads.length" aria-hidden="true">
        <div
          v-for="i in 8"
          :key="i"
          class="flex gap-2 border-b border-line px-9"
          :class="wide ? 'items-center' : 'flex-col py-3.5'"
          :style="wide ? { height: `${rowHeight}px` } : undefined"
        >
          <span :class="wide && 'w-(--sender-width) mr-1 shrink-0'">
            <span
              class="block h-2.5 rounded bg-active"
              :style="{ width: `${34 + ((i * 17) % 26)}%` }"
            />
          </span>
          <span class="h-2.5 w-4/5 rounded bg-hover" />
        </div>
      </div>
      <div v-else-if="!mail.threads.length" class="px-8 py-16 text-center">
        <p class="font-medium">{{ empty.title }}</p>
        <p class="mx-auto mt-1 max-w-64 text-ink-3">{{ empty.body }}</p>
        <Btn
          v-if="mail.unreadOnly && !mail.search"
          class="mt-4"
          @click="mail.filter({ unread: false })"
          >Show all</Btn
        >
        <Btn v-else-if="!mail.accounts.length" class="mt-4" @click="ui.openSettings('accounts')"
          >Add an account</Btn
        >
      </div>
      <ul
        v-else
        class="relative"
        :style="{ height: `${list.getTotalSize()}px` }"
        @keydown="keys"
        @contextmenu="showMenu"
        @focusin="focusIn"
        @focusout="focusOut"
        @mousedown.capture="pointerDown"
        @click="clicked"
      >
        <li
          v-for="r in rows"
          :key="String(r.key)"
          :data-id="r.key"
          class="absolute inset-x-0 top-0"
          :style="{ height: `${r.size}px`, transform: `translateY(${r.start}px)` }"
          :aria-setsize="mail.cursor ? -1 : mail.threads.length"
          :aria-posinset="r.index + 1"
        >
          <ThreadRow
            v-if="mail.threads[r.index]"
            :thread="mail.threads[r.index]!"
            :category="mail.categoryById.get(mail.threads[r.index]!.categoryId ?? '') ?? null"
            :open="mail.openId === mail.threads[r.index]!.id"
            :checked="mail.checked.has(mail.threads[r.index]!.id)"
            :selecting="mail.checked.size > 0"
            :compact="compact"
            :wide="wide"
            :tab-stop="r.index === tabStop"
            :menu="menu?.ids.includes(mail.threads[r.index]!.id)"
            @open="pick(mail.threads[r.index]!.id)"
            @toggle="mail.toggle(mail.threads[r.index]!.id)"
            @range="range(mail.threads[r.index]!.id)"
          />
        </li>
      </ul>
    </div>
    <RowMenu ref="menu" :focus="focusAfterMenu" />
  </section>
</template>
