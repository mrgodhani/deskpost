<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import CommandPalette from './components/CommandPalette.vue'
import Composer from './components/mail/Composer.vue'
import DraftList from './components/mail/DraftList.vue'
import Drawer from './components/mail/Drawer.vue'
import Reader from './components/mail/Reader.vue'
import Sidebar from './components/mail/Sidebar.vue'
import ThreadList from './components/mail/ThreadList.vue'
import SettingsView from './components/settings/SettingsView.vue'
import Shortcuts from './components/settings/Shortcuts.vue'
import Btn from './components/ui/Btn.vue'
import Modal from './components/ui/Modal.vue'
import Splitter from './components/ui/Splitter.vue'
import Toasts from './components/ui/Toasts.vue'
import Tooltip from './components/ui/Tooltip.vue'
import Welcome from './components/Welcome.vue'
import { isDesktop, setBackend, toAppError, useBackend } from './lib/api'
import { createKeyReader, isMac, type CommandId } from './lib/commands'
import { readMailto } from './lib/format'
import { useAi } from './stores/ai'
import { useCompose } from './stores/compose'
import { useMail } from './stores/mail'
import { usePanes } from './stores/panes'
import { useSettings } from './stores/settings'
import { useUi } from './stores/ui'

const mail = useMail()
const compose = useCompose()
const ai = useAi()
const settings = useSettings()
const ui = useUi()
const panes = usePanes()
const phase = ref<'starting' | 'welcome' | 'ready' | 'failed'>('starting')
const failure = ref('')
const sample = ref(false)
const list = ref<InstanceType<typeof ThreadList>>()
const reader = ref<InstanceType<typeof Reader>>()
const overlay = isDesktop() && isMac
/** With one column, the list and the open conversation take turns. */
const single = computed(() => panes.layout === 'one' && mail.listPlace)
const selecting = computed(() => mail.checked.size > 0)
const reading = computed(() => mail.openId !== null && !selecting.value)
let stops: (() => void)[] = []

const linkHost = computed(() => {
  try {
    return new URL(ui.pendingLink ?? '').host
  } catch {
    return ui.pendingLink ?? ''
  }
})

async function boot() {
  phase.value = 'starting'
  stops.forEach((stop) => stop())
  stops = []
  const api = useBackend()
  sample.value = api.sample
  try {
    await settings.load()
    stops = await Promise.all([
      api.on('mail-changed', () => void mail.changed()),
      api.on('outbox-changed', () => void compose.load()),
      api.on('sync-state', mail.setSync),
      api.on('notice', (message) => ui.toast(message, { tone: 'error' })),
      api.on('link-clicked', follow),
    ])
    await mail.loadBasics()
    phase.value = mail.accounts.length ? 'ready' : 'welcome'
    if (phase.value === 'ready') mail.go('inbox', { account: null })
    // Mail stays readable when the credential store does not answer.
    ai.load().catch(ui.reportError)
    await compose.load()
  } catch (error) {
    failure.value = toAppError(error).message
    phase.value = 'failed'
  }
}

/**
 * An address opens the composer, on the account that got the message with the
 * link. A page waits for the person to agree.
 */
function follow(url: string) {
  const letter = readMailto(url)
  if (!letter) ui.pendingLink = url
  else void compose.write(letter.to, letter.subject, letter.body, mail.detail?.summary.accountId)
}

async function look() {
  const { createSampleBackend } = await import('./lib/sample/backend')
  setBackend(createSampleBackend())
  await boot()
}

/** Reloading drops the in-memory sample mailbox and returns to the real one. */
const leave = () => location.reload()

function openLink() {
  const url = ui.pendingLink
  ui.pendingLink = null
  if (url) useBackend().openExternal(url).catch(ui.reportError)
}

const flag = (id: 'favourite' | 'unread') => {
  const rows = mail.threads.filter((t) => mail.targets.includes(t.id))
  if (id === 'favourite')
    return mail.apply({
      type: rows.length && rows.every((t) => t.favourite) ? 'unfavourite' : 'favourite',
    })
  return mail.apply({ type: rows.some((t) => t.unread) ? 'markRead' : 'markUnread' })
}
const isBinned = () => mail.place === 'trash' || mail.place === 'junk'

const run: Record<CommandId, () => unknown> = {
  reply: () => compose.respond('reply'),
  replyAll: () => compose.respond('replyAll'),
  forward: () => compose.respond('forward'),
  archive: () => !isBinned() && mail.place !== 'archive' && mail.apply({ type: 'archive' }),
  delete: () => !isBinned() && mail.apply({ type: 'delete' }),
  junk: () => !isBinned() && mail.apply({ type: 'junk' }),
  snooze: () => mail.targets.length && reader.value?.snooze(),
  favourite: () => flag('favourite'),
  unread: () => flag('unread'),
  categorize: () => mail.targets.length && reader.value?.categorize(),
  askAi: () =>
    mail.openId !== null && !mail.checked.size && !compose.docked && ai.open(mail.openId),
  undo: () => ui.undo(),
  next: () => mail.step(1),
  previous: () => mail.step(-1),
  select: () => mail.openId !== null && mail.toggle(mail.openId),
  search: () => {
    if (!mail.listPlace) mail.go('inbox')
    void nextTick(() => list.value?.focusSearch())
  },
  goInbox: () => mail.go('inbox'),
  goFavourites: () => mail.go('favourites'),
  goDrafts: () => mail.go('drafts'),
  goSent: () => mail.go('sent'),
  goArchive: () => mail.go('archive'),
  compose: () => compose.create(),
  palette: () => (ui.palette = !ui.palette),
  sync: () => mail.syncNow(),
  settings: () => ui.openSettings(),
  theme: () =>
    settings.update({
      theme: document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark',
    }),
  shortcuts: () => (ui.shortcuts = true),
}
const execute = (id: CommandId) => void run[id]()
const read = createKeyReader(
  execute,
  () =>
    phase.value !== 'ready' ||
    ui.shortcuts ||
    ui.pendingLink !== null ||
    ui.drawer ||
    !!document.querySelector('dialog[open]') ||
    ui.screen === 'settings',
  () => settings.values.singleKeyShortcuts,
)

function onKey(event: KeyboardEvent) {
  read(event)
  if (event.key !== 'Escape' || event.defaultPrevented || document.querySelector('dialog[open]'))
    return
  if (ui.screen === 'settings') ui.screen = 'mail'
  else if (mail.checked.size) mail.checked = new Set()
  else if (ai.isOpen) ai.close()
  else mail.close()
}

watch(
  () => panes.layout,
  () => (ui.drawer = false),
)

onMounted(() => {
  addEventListener('keydown', onKey)
  addEventListener('resize', panes.measure)
  panes.measure()
  void boot()
})
onBeforeUnmount(() => {
  removeEventListener('keydown', onKey)
  removeEventListener('resize', panes.measure)
  stops.forEach((stop) => stop())
})
</script>

<template>
  <div
    class="flex h-full flex-col"
    :data-overlay="overlay || undefined"
    :data-resizing="panes.dragging || undefined"
    :style="{
      '--sidebar-width': `${panes.widths.sidebar}px`,
      '--list-width': `${panes.widths.list}px`,
    }"
  >
    <div v-if="phase === 'failed'" class="grid h-full place-items-center p-10 text-center">
      <div>
        <h1 class="text-lg font-semibold">Sortwren could not open your mail</h1>
        <p class="selectable mt-1 max-w-md text-ink-2">{{ failure }}</p>
        <p class="mt-1 text-ink-3">Mail at your provider is not affected.</p>
        <Btn variant="primary" class="mt-4" @click="boot">Try again</Btn>
      </div>
    </div>
    <Welcome v-else-if="phase === 'welcome'" @sample="look" @done="boot" />
    <template v-else-if="phase === 'ready'">
      <div
        v-if="sample"
        class="flex min-h-8 shrink-0 items-center justify-center gap-2 bg-accent-soft px-3 py-1.5 text-center text-sm text-accent-ink"
        :inert="ui.drawer"
      >
        <span>Sample mailbox. The people and messages are invented, and nothing is sent.</span>
        <button
          type="button"
          class="rounded px-1.5 font-semibold underline underline-offset-2"
          @click="leave"
        >
          Leave
        </button>
      </div>
      <div class="flex min-h-0 flex-1" :class="single && 'flex-col'" :inert="ui.drawer">
        <SettingsView v-if="ui.screen === 'settings'" />
        <template v-else>
          <template v-if="panes.layout === 'three'">
            <Sidebar />
            <Splitter pane="sidebar" label="Resize sidebar" controls="sidebar" />
          </template>
          <DraftList v-if="!mail.listPlace" />
          <template v-else>
            <ThreadList v-show="!single || !reading" ref="list" />
            <Splitter
              v-if="panes.layout === 'three'"
              pane="list"
              label="Resize conversation list"
              controls="conversations"
            />
            <Reader
              v-show="!single || reading || selecting"
              ref="reader"
              :bar-only="single && selecting"
              :back="single && reading"
            />
          </template>
        </template>
      </div>
      <Drawer v-if="ui.drawer && panes.layout !== 'three'" />
      <Composer v-if="compose.draft && !compose.docked" />
      <CommandPalette v-if="ui.palette" @run="(id) => nextTick(() => execute(id))" />
      <Modal
        v-if="ui.shortcuts"
        title="Keyboard shortcuts"
        width="46rem"
        @close="ui.shortcuts = false"
        ><div class="overflow-y-auto px-5 pt-4 pb-2"><Shortcuts /></div
      ></Modal>
      <Modal v-if="ui.pendingLink" title="Open this link?" @close="ui.pendingLink = null">
        <div class="px-5 pt-2">
          <p class="text-ink-2">
            It goes to <strong class="font-semibold text-ink">{{ linkHost }}</strong>.
          </p>
          <p
            class="selectable mt-2 max-h-28 overflow-y-auto rounded-md bg-sunken p-2.5 text-sm break-all text-ink-2"
          >
            {{ ui.pendingLink }}
          </p>
        </div>
        <div class="flex justify-end gap-2 p-5">
          <Btn @click="ui.pendingLink = null">Cancel</Btn
          ><Btn variant="primary" @click="openLink">Open in browser</Btn>
        </div>
      </Modal>
    </template>
    <Toasts />
    <Tooltip />
  </div>
</template>
