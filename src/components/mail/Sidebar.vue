<script setup lang="ts">
import {
  Archive,
  ChevronsUpDown,
  Clock,
  FileText,
  Inbox,
  OctagonAlert,
  RefreshCw,
  Search,
  Send,
  Settings,
  SquarePen,
  Star,
  Trash2,
} from '@lucide/vue'
import { computed, type Component } from 'vue'
import { relative } from '@/lib/format'
import { useCompose } from '@/stores/compose'
import { useAgents } from '@/stores/agents'
import { useMail, type Place } from '@/stores/mail'
import { useUi } from '@/stores/ui'
import Dot from '../ui/Dot.vue'
import IconBtn from '../ui/IconBtn.vue'
import Logo from '../ui/Logo.vue'
import Menu from '../ui/Menu.vue'
import MenuItem from '../ui/MenuItem.vue'
import AgentLine from './AgentLine.vue'
import UpdateLine from './UpdateLine.vue'

const mail = useMail()
const compose = useCompose()
const ui = useUi()
const agents = useAgents()

interface Item {
  place: Place
  label: string
  icon: Component
  count?: number
}

const places = computed<Item[]>(() => [
  { place: 'inbox', label: 'Inbox', icon: Inbox, count: mail.counts.inboxUnread },
  { place: 'favourites', label: 'Favourites', icon: Star, count: mail.counts.favourites },
  { place: 'snoozed', label: 'Snoozed', icon: Clock, count: mail.counts.snoozed },
  { place: 'drafts', label: 'Drafts', icon: FileText, count: mail.counts.drafts },
  { place: 'scheduled', label: 'Outbox', icon: Send, count: compose.scheduled.length },
])
const folders: Item[] = [
  { place: 'sent', label: 'Sent', icon: Send },
  { place: 'archive', label: 'Archive', icon: Archive },
  { place: 'junk', label: 'Junk', icon: OctagonAlert },
  { place: 'trash', label: 'Trash', icon: Trash2 },
]

const account = computed(() => mail.accounts.find((a) => a.id === mail.accountId))
const states = computed(() =>
  Object.values(mail.sync).filter((s) => !mail.accountId || s.accountId === mail.accountId),
)
const problem = computed(() => states.value.find((s) => s.phase === 'error'))
const status = computed(() => {
  if (problem.value) return 'Sync problem'
  if (states.value.some((s) => s.phase === 'syncing')) return 'Checking for mail'
  if (states.value.length && states.value.every((s) => s.phase === 'offline')) return 'Offline'
  const last = Math.max(0, ...states.value.map((s) => s.lastSuccess ?? 0))
  return last ? `Checked ${relative(last)}` : 'Not checked yet'
})
/** Said after the status while agents may connect and Sortwren waits for them. */
const agentsAllowed = computed(() => !!agents.state?.allowed && agents.state.listening)
const syncing = computed(() => states.value.some((s) => s.phase === 'syncing'))

const isHere = (place: Place, category: string | null = null) =>
  ui.screen === 'mail' && mail.place === place && mail.categoryId === category && !mail.search

const row =
  'flex h-7.5 w-full items-center gap-2.5 rounded-md px-2 text-left text-base transition-colors hover:bg-hover aria-[current=page]:bg-active aria-[current=page]:font-medium aria-[current=page]:text-ink'
</script>

<template>
  <nav
    id="sidebar"
    class="flex w-(--sidebar-width) shrink-0 flex-col border-r border-line bg-app text-ink-2"
    aria-label="Mailboxes"
  >
    <div class="titlebar-inset px-3 pt-3 pb-2" data-tauri-drag-region>
      <Menu v-if="mail.accounts.length" label="Accounts" :width="248">
        <template #trigger="{ toggle, attrs }">
          <button
            type="button"
            v-bind="attrs"
            class="flex h-9 w-[calc(var(--sidebar-width)-1.75rem)] items-center gap-2 rounded-md px-1.5 text-left text-ink hover:bg-hover aria-expanded:bg-active"
            @click="toggle"
          >
            <Logo :word="false" :size="22" />
            <span class="min-w-0 flex-1 truncate font-semibold">{{
              account?.email ?? 'All accounts'
            }}</span>
            <ChevronsUpDown class="size-3.5 shrink-0 text-ink-3" aria-hidden="true" />
          </button>
        </template>
        <MenuItem :checked="!mail.accountId" @click="mail.go('inbox', { account: null })"
          >All accounts</MenuItem
        >
        <MenuItem
          v-for="a in mail.accounts"
          :key="a.id"
          :checked="mail.accountId === a.id"
          @click="mail.go('inbox', { account: a.id })"
          >{{ a.email }}</MenuItem
        >
        <div class="my-1 h-px bg-line" />
        <MenuItem :icon="Settings" @click="ui.openSettings('accounts')">Manage accounts</MenuItem>
      </Menu>
      <Logo v-else class="h-9 px-1.5 text-ink" />
    </div>

    <div class="flex gap-1.5 px-3 pb-3">
      <button
        type="button"
        class="flex h-8 flex-1 items-center gap-2 rounded-md bg-accent px-2.5 font-medium whitespace-nowrap text-on-accent transition-colors hover:bg-accent-hover"
        @click="compose.create()"
      >
        <SquarePen class="size-4" :stroke-width="1.75" aria-hidden="true" />
        New message
      </button>
      <button
        type="button"
        aria-label="Command palette"
        data-tip="Command palette"
        data-keys="Mod+K"
        class="grid size-8 place-items-center rounded-md border border-line-strong bg-surface text-ink-2 hover:bg-hover hover:text-ink"
        @click="ui.palette = true"
      >
        <Search class="size-4" :stroke-width="1.75" aria-hidden="true" />
      </button>
    </div>

    <div class="min-h-0 flex-1 overflow-y-auto px-3 pb-3">
      <ul>
        <li v-for="p in places" :key="p.place">
          <button
            type="button"
            :class="row"
            :aria-current="isHere(p.place) ? 'page' : undefined"
            @click="mail.go(p.place)"
          >
            <component
              :is="p.icon"
              class="size-4 shrink-0"
              :stroke-width="1.75"
              aria-hidden="true"
            />
            <span class="flex-1 truncate">{{ p.label }}</span>
            <span v-if="p.count" class="tabular text-sm text-ink-3">{{ p.count }}</span>
          </button>
        </li>
      </ul>

      <div class="mt-4 flex items-center justify-between pr-1 pl-2">
        <h2 class="text-sm font-medium text-ink-3">Categories</h2>
        <button
          type="button"
          class="rounded px-1 text-sm text-ink-3 hover:bg-hover hover:text-ink"
          @click="ui.openSettings('sorting')"
        >
          Edit
        </button>
      </div>
      <ul class="mt-1">
        <li v-for="c in mail.categories" :key="c.id">
          <button
            type="button"
            :class="row"
            :aria-current="isHere('inbox', c.id) ? 'page' : undefined"
            @click="mail.go('inbox', { category: c.id })"
          >
            <span class="grid size-4 place-items-center"><Dot :color="c.color" /></span>
            <span class="flex-1 truncate">{{ c.name }}</span>
            <span v-if="mail.counts.categories[c.id]" class="tabular text-sm text-ink-3">{{
              mail.counts.categories[c.id]
            }}</span>
          </button>
        </li>
      </ul>

      <h2 class="mt-4 pl-2 text-sm font-medium text-ink-3">Folders</h2>
      <ul class="mt-1">
        <li v-for="p in folders" :key="p.place">
          <button
            type="button"
            :class="row"
            :aria-current="isHere(p.place) ? 'page' : undefined"
            @click="mail.go(p.place)"
          >
            <component
              :is="p.icon"
              class="size-4 shrink-0"
              :stroke-width="1.75"
              aria-hidden="true"
            />
            <span class="truncate">{{ p.label }}</span>
          </button>
        </li>
      </ul>
    </div>

    <div class="border-t border-line px-3 py-2">
      <UpdateLine />
      <AgentLine />
      <div class="flex items-center gap-1">
        <!-- The status may take two or three lines: cut off, it would not say what it is for. -->
        <p class="min-w-0 flex-1 px-1.5 text-sm text-ink-3">
          <button
            v-if="problem"
            type="button"
            class="-mx-1.5 block max-w-[calc(100%+0.75rem)] truncate rounded px-1.5 py-1 text-left font-medium text-danger hover:bg-danger-soft"
            :data-tip="problem.message ?? undefined"
            @click="ui.openSettings('accounts')"
          >
            {{ status }}
          </button>
          <template v-else>{{ status }}{{ agentsAllowed ? '. ' : '' }}</template>
          <span v-if="agentsAllowed">Agents allowed</span>
        </p>
        <IconBtn
          :icon="RefreshCw"
          command="sync"
          :disabled="!mail.accounts.length"
          :class="syncing && '[&_svg]:animate-spin'"
          @click="mail.syncNow()"
        />
        <IconBtn :icon="Settings" command="settings" @click="ui.openSettings()" />
      </div>
    </div>
  </nav>
</template>
