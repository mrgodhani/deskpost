<script setup lang="ts">
import { useVirtualizer } from '@tanstack/vue-virtual'
import { Search, X } from '@lucide/vue'
import { computed, nextTick, ref, watch } from 'vue'
import { restoreFocus } from '@/lib/focus'
import { useMail, type Place } from '@/stores/mail'
import { usePanes } from '@/stores/panes'
import { useSettings } from '@/stores/settings'
import { useUi } from '@/stores/ui'
import Btn from '../ui/Btn.vue'
import MailboxesButton from './MailboxesButton.vue'
import ThreadRow from './ThreadRow.vue'

const mail = useMail()
const settings = useSettings()
const panes = usePanes()
const ui = useUi()
const scroller = ref<HTMLElement>()
const searchBox = ref<HTMLInputElement>()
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

const compact = computed(() => settings.values.density === 'compact')
const list = useVirtualizer(
  computed(() => ({
    count: mail.threads.length,
    getScrollElement: () => scroller.value ?? null,
    estimateSize: () => (compact.value ? 56 : 83),
    getItemKey: (i: number) => mail.threads[i]?.id ?? i,
    overscan: 8,
  })),
)
const rows = computed(() => list.value.getVirtualItems())

watch(compact, () => list.value.measure())
watch(rows, (now) => {
  const last = now.at(-1)
  if (last && last.index > mail.threads.length - 12) void mail.loadMore()
})
watch(
  () => mail.openIndex,
  (i) => i >= 0 && list.value.scrollToIndex(i, { align: 'auto' }),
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

/** The row that Tab stops on: the open one, or the first one in view. */
const tabStop = computed(() => {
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

function arrows(event: KeyboardEvent) {
  const by = ({ ArrowDown: 1, ArrowUp: -1 } as Record<string, number>)[event.key]
  const item = (event.target as Element).closest('li')
  if (!by || !item || event.metaKey || event.ctrlKey || event.altKey) return
  event.preventDefault()
  const at = Number(item.getAttribute('aria-posinset')) - 1 + by
  const next = mail.threads[at]
  if (next) void mail.open(next.id)
  if (at > mail.threads.length - 8) void mail.loadMore()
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
defineExpose({ focusSearch })
</script>

<template>
  <section
    id="conversations"
    class="flex w-(--list-width) flex-col border-r border-line bg-surface"
    :class="panes.layout === 'one' ? 'min-h-0 flex-1' : 'shrink-0'"
    aria-label="Conversations"
  >
    <header class="border-b border-line px-3 pt-3 pb-2.5">
      <div class="flex h-9 items-center gap-2 pl-1" data-tauri-drag-region>
        <MailboxesButton />
        <h1 class="truncate text-lg font-semibold tracking-tight">{{ title }}</h1>
        <div class="ml-auto flex rounded-md bg-sunken p-0.5" role="group" aria-label="Show">
          <button
            v-for="o in [false, true]"
            :key="String(o)"
            type="button"
            :aria-pressed="mail.unreadOnly === o"
            class="h-6 rounded px-2 text-sm font-medium text-ink-3 hover:text-ink aria-pressed:bg-raised aria-pressed:text-ink aria-pressed:shadow-xs"
            @click="mail.filter({ unread: o })"
          >
            {{ o ? 'Unread' : 'All' }}
          </button>
        </div>
      </div>
      <div class="relative mt-1.5">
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
    </header>

    <div
      v-if="mail.checked.size"
      class="@container flex items-center gap-1 border-b border-line bg-accent-soft py-1 pr-2 pl-4 text-sm whitespace-nowrap"
    >
      <span class="font-medium text-accent-ink"
        >{{ mail.checked.size.toLocaleString() }}
        <span class="@max-[21rem]:hidden">{{
          mail.checked.size === 1 ? 'conversation' : 'conversations'
        }}</span>
        selected</span
      >
      <button
        type="button"
        class="ml-auto h-7 rounded-md px-2 font-medium text-accent-ink hover:bg-hover"
        @click="mail.toggleAll()"
      >
        {{ mail.checked.size === mail.threads.length ? 'Select none' : 'Select all shown' }}
      </button>
      <button
        type="button"
        class="h-7 rounded-md px-2 font-medium text-accent-ink hover:bg-hover"
        @click="mail.checked = new Set()"
      >
        Clear
      </button>
    </div>

    <div ref="scroller" class="min-h-0 flex-1 overflow-y-auto" :aria-busy="mail.loading">
      <div v-if="mail.listError" class="px-6 py-14 text-center">
        <p class="font-medium">The list could not be loaded</p>
        <p class="mt-1 text-ink-3">{{ mail.listError }}</p>
        <Btn class="mt-4" @click="mail.loadThreads()">Try again</Btn>
      </div>
      <div v-else-if="mail.loading && !mail.threads.length" aria-hidden="true">
        <div v-for="i in 8" :key="i" class="flex flex-col gap-2 border-b border-line px-9 py-3.5">
          <span class="h-2.5 rounded bg-active" :style="{ width: `${34 + ((i * 17) % 26)}%` }" />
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
      <ul v-else class="relative" :style="{ height: `${list.getTotalSize()}px` }" @keydown="arrows">
        <li
          v-for="r in rows"
          :key="String(r.key)"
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
            :tab-stop="r.index === tabStop"
            @open="mail.open(mail.threads[r.index]!.id)"
            @toggle="mail.toggle(mail.threads[r.index]!.id)"
          />
        </li>
      </ul>
    </div>
  </section>
</template>
