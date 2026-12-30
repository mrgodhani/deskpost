<script setup lang="ts">
import {
  computed,
  defineAsyncComponent,
  nextTick,
  onBeforeUnmount,
  onMounted,
  ref,
  watch,
} from 'vue'
import CommandPalette from './components/CommandPalette.vue'
import Composer from './components/mail/Composer.vue'
import DeleteForever from './components/mail/DeleteForever.vue'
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
import UpdateQuestion from './components/UpdateQuestion.vue'
import { isDesktop, toAppError, useBackend } from './lib/api'
import { createKeyReader, isMac, type CommandId } from './lib/commands'
import { isFocusFree, restoreFocus } from './lib/focus'
import { participants, readMailto } from './lib/format'
import type { AppError } from './lib/types'
import { useActions } from './stores/actions'
import { useAgents } from './stores/agents'
import { useAi } from './stores/ai'
import { useCompose } from './stores/compose'
import { useMail } from './stores/mail'
import { usePanes } from './stores/panes'
import { useSettings } from './stores/settings'
import { useUi } from './stores/ui'
import { useUpdates } from './stores/updates'

/** Loaded only when they are needed, so that every other start has less to read. */
const Welcome = defineAsyncComponent(() => import('./components/Welcome.vue'))
const CannotOpen = defineAsyncComponent(() => import('./components/CannotOpen.vue'))

const mail = useMail()
const compose = useCompose()
const ai = useAi()
const actions = useActions()
const settings = useSettings()
const ui = useUi()
const panes = usePanes()
const agents = useAgents()
const updates = useUpdates()
const phase = ref<'starting' | 'welcome' | 'ready' | 'failed'>('starting')
const failure = ref<AppError>()
/** Opening takes a moment only when the database is converted, or the system asks for a password. */
const slow = ref(false)
const sample = ref(false)
/** Whether to check for updates automatically. Not asked during the first run. */
const asking = ref(false)
const list = ref<InstanceType<typeof ThreadList>>()
const reader = ref<InstanceType<typeof Reader>>()
const overlay = isDesktop() && isMac
/** Settings has its sections there, also while the sidebar of the mail is hidden. */
const sidebarWidth = computed(() =>
  panes.sidebarBeside || ui.screen === 'settings' ? panes.widths.sidebar : 0,
)
/** The list and the open conversation take turns in one place. */
const single = computed(() => panes.reading === 'turns' && mail.listPlace)
/** While selecting, the list keeps that place. */
const reading = computed(() => mail.openId !== null && !mail.checked.size)
const covered = computed(() => single.value && reading.value)
/** Settings, Drafts and Outbox have the whole window, whatever the layout. */
const mailShown = computed(() => phase.value === 'ready' && ui.screen === 'mail' && mail.listPlace)
/** There J and K only move through the list, so that a step on the way opens and reads nothing. */
const moving = computed(() => single.value && !covered.value)
/**
 * What a screen reader hears when another conversation comes up in the place of the list: with no
 * row to go to, the focus stays where it is.
 */
const said = ref('')
let saying: ReturnType<typeof setTimeout> | undefined
watch([covered, () => mail.openId, () => ui.toasts], ([now, id, toasts], [was, before, old]) => {
  if (now === was && id === before) return
  clearTimeout(saying)
  // Emptied first, or the same words again would not be read out.
  said.value = ''
  if (!now || !was) return
  const say = () => {
    const summary = mail.detail?.summary ?? mail.threads.find((t) => t.id === id)
    if (summary)
      said.value = `${participants(summary.participants)}, ${summary.subject.trim() || 'No subject'}`
  }
  // Only the last of several steps, and after the message about the action that led here.
  saying = setTimeout(say, toasts === old ? 300 : 2000)
})
let stops: (() => void)[] = []

const linkHost = computed(() => {
  try {
    return new URL(ui.pendingLink ?? '').host
  } catch {
    return ui.pendingLink ?? ''
  }
})

async function boot(fresh = false) {
  phase.value = 'starting'
  stops.forEach((stop) => stop())
  stops = []
  const api = useBackend()
  sample.value = api.sample
  slow.value = false
  const timer = setTimeout(() => (slow.value = true), 1000)
  try {
    // Nothing else has an answer before this has, except about updates.
    await (fresh ? api.startOver() : api.openMail())
    await settings.load()
    stops = await Promise.all([
      api.on('mail-changed', () => void mail.changed()),
      api.on('outbox-changed', () => void compose.load()),
      api.on('drafts-changed', () => void compose.load()),
      api.on('sync-state', mail.setSync),
      api.on('notice', (message) => ui.toast(message, { tone: 'error' })),
      api.on('link-clicked', follow),
      // The line in the sidebar counts up. A count that could not be asked for stays as it was.
      api.on('agent-activity', () => void agents.load().catch(() => {})),
    ])
    await mail.loadBasics()
    phase.value = mail.accounts.length ? 'ready' : 'welcome'
    if (phase.value === 'ready') mail.go('inbox', { account: null })
    asking.value =
      phase.value === 'ready' && updates.canCheck && settings.values.automaticUpdateChecks === null
    // Mail stays readable when the credential store does not answer.
    ai.load().catch(ui.reportError)
    agents.load().catch(ui.reportError)
    await compose.load()
  } catch (error) {
    failure.value = toAppError(error)
    phase.value = 'failed'
  } finally {
    clearTimeout(timer)
  }
}

/** The first account is there: straight to its inbox. */
async function enter() {
  try {
    await mail.loadBasics()
  } catch (error) {
    failure.value = toAppError(error)
    phase.value = 'failed'
    return
  }
  phase.value = 'ready'
  mail.go('inbox', { account: null })
  await nextTick()
  restoreFocus(document.querySelector('#conversations'))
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

function openLink() {
  const url = ui.pendingLink
  ui.pendingLink = null
  if (url) useBackend().openExternal(url).catch(ui.reportError)
}

/** Without the mail there is no About, and the screen shows the same status. */
function checkUpdates() {
  if (phase.value === 'ready') ui.openSettings('about')
  updates.check()
}

/** Where the buttons are for what an action is for. */
const shown = () => (actions.bulk ? list.value : reader.value)

const run: Record<CommandId, () => unknown> = {
  reply: () => compose.respond('reply'),
  replyAll: () => compose.respond('replyAll'),
  forward: () => compose.respond('forward'),
  archive: () => mail.apply({ type: 'archive' }),
  delete: () => mail.apply({ type: 'delete' }),
  junk: () => mail.apply({ type: 'junk' }),
  snooze: () => shown()?.snooze(),
  favourite: () => actions.flipFavourite(),
  unread: () => actions.flipUnread(),
  categorize: () => shown()?.categorize(),
  askAi: () => mail.openId !== null && ai.open(mail.openId),
  undo: () => ui.undo(),
  next: () => (moving.value ? list.value?.move(1) : mail.step(1)),
  previous: () => (moving.value ? list.value?.move(-1) : mail.step(-1)),
  select: () => {
    const id = list.value?.focusedId() ?? mail.openId
    if (id !== null) mail.toggle(id)
  },
  selectAll: () => mail.checkAll(),
  search: () => {
    if (!mail.listPlace) mail.go('inbox')
    // The field is in the header, which gives way to the selection and, in one
    // column, to the open conversation.
    mail.checked = new Set()
    if (single.value) mail.close()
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
  agentSettings: () => ui.openSettings('agents'),
  reviewAgents: () => ui.openSettings('agents', 'what-agents-did'),
  theme: () =>
    settings.update({
      theme: document.documentElement.dataset.theme === 'dark' ? 'light' : 'dark',
    }),
  readingRight: () => settings.update({ readingPane: 'right' }),
  readingBelow: () => settings.update({ readingPane: 'below' }),
  readingHidden: () => settings.update({ readingPane: 'hidden' }),
  sidebar: () => settings.update({ sidebarHidden: !settings.values.sidebarHidden }),
  checkUpdates,
  shortcuts: () => (ui.shortcuts = true),
}
const execute = (id: CommandId) => void (actions.can(id) && run[id]())
/** The palette goes first, so that the command finds the focus where it was before. */
async function choose(id: CommandId) {
  ui.palette = false
  await nextTick()
  execute(id)
}
/**
 * A reply is worked out in Rust before it opens. A key pressed meanwhile is meant for the reply,
 * not for the mail behind it, so it does nothing. Another way to answer takes the place of the
 * first, and the palette opens as it does over everything else.
 */
const waits = (id: CommandId) =>
  compose.pending && !['reply', 'replyAll', 'forward', 'palette'].includes(id)
const read = createKeyReader(
  (id) => void (waits(id) || execute(id)),
  () =>
    phase.value !== 'ready' ||
    ui.shortcuts ||
    ui.pendingLink !== null ||
    ui.drawer ||
    !!document.querySelector('dialog[open]') ||
    ui.screen === 'settings',
  () => settings.values.singleKeyShortcuts,
  // In a field or a message, this key selects the text.
  (id) => id !== 'selectAll' || !!list.value?.hasFocus(),
)

/** Without a focus, keys would still reach the shortcuts, and Escape an open dialog. */
function swallow(event: KeyboardEvent) {
  if (!ui.blocked) return
  event.preventDefault()
  event.stopImmediatePropagation()
}

function onKey(event: KeyboardEvent) {
  read(event)
  if (event.key !== 'Escape' || event.defaultPrevented || document.querySelector('dialog[open]'))
    return
  if (ui.screen === 'settings') ui.screen = 'mail'
  else if (mail.checked.size) mail.checked = new Set()
  else if (ai.isOpen) ai.close()
  else mail.close()
}

/**
 * An update failed when nobody was there to read why. Said where there is an About that explains it,
 * and not behind the question. Taken from the state, so it is not lost if the window listens late.
 */
watch(
  () => (phase.value === 'ready' && !asking.value && updates.state?.failedOnQuit) || null,
  (version) =>
    ui.toast(`Version ${version} could not be installed when you quit.`, {
      tone: 'error',
      action: { label: 'Open About', run: () => ui.openSettings('about') },
    }),
  { once: true },
)

watch([() => panes.room, () => panes.sidebarBeside], () => (ui.drawer = false))
/**
 * The sidebar, and the button that stands in for it, take the focus along when they go. The list
 * may give it a better place first.
 */
watch(
  () => panes.sidebarBeside,
  () => void (isFocusFree() || setTimeout(() => restoreFocus())),
)

onMounted(async () => {
  addEventListener('keydown', swallow, true)
  addEventListener('keydown', onKey)
  addEventListener('resize', panes.measure)
  panes.measure()
  await updates.listen(checkUpdates)
  void boot()
})
onBeforeUnmount(() => {
  clearTimeout(saying)
  removeEventListener('keydown', swallow, true)
  removeEventListener('keydown', onKey)
  removeEventListener('resize', panes.measure)
  stops.forEach((stop) => stop())
})
</script>

<template>
  <div
    class="flex h-full flex-col"
    :inert="ui.blocked"
    :data-overlay="overlay || undefined"
    :data-short="panes.short || undefined"
    :data-resizing="panes.dragging || undefined"
    :style="{
      '--sidebar-width': `${sidebarWidth}px`,
      '--list-width': `${panes.widths.list}px`,
      '--sender-width': `${panes.senderWidth}px`,
      '--list-height': `${panes.listHeight}px`,
    }"
  >
    <!-- Here from the start, as a screen reader announces only what changes in it. -->
    <div
      v-if="phase === 'starting'"
      role="status"
      class="grid h-full place-items-center text-ink-2"
      data-tauri-drag-region
    >
      {{ slow ? 'Opening your mail' : '' }}
    </div>
    <CannotOpen
      v-else-if="phase === 'failed' && failure"
      :error="failure"
      @retry="boot()"
      @start-over="boot(true)"
    />
    <Welcome v-else-if="phase === 'welcome'" @done="enter" />
    <template v-else-if="phase === 'ready'">
      <div
        v-if="sample"
        class="flex min-h-8 shrink-0 items-center justify-center bg-accent-soft px-3 py-1.5 text-center text-sm text-accent-ink"
        :inert="ui.drawer"
      >
        Sample mailbox. The people and messages are invented, and nothing is sent.
      </div>
      <div class="flex min-h-0 flex-1" :inert="ui.drawer">
        <SettingsView v-if="ui.screen === 'settings'" />
        <template v-else>
          <template v-if="panes.sidebarBeside">
            <Sidebar />
            <Splitter size="sidebar" label="Resize sidebar" controls="sidebar" />
          </template>
          <DraftList v-if="!mail.listPlace" />
          <!-- One box for every layout, as panes made again would load the message again. -->
          <div
            v-else
            class="flex min-h-0 min-w-0 flex-1"
            :class="panes.reading !== 'right' && 'flex-col'"
          >
            <ThreadList v-show="!covered" ref="list" :covered="covered" />
            <Splitter
              v-if="panes.room === 'three' && panes.reading === 'right'"
              size="list"
              label="Resize conversation list"
              controls="conversations"
            />
            <Splitter
              v-else-if="panes.reading === 'below'"
              size="listHeight"
              label="Resize conversation list"
              controls="conversations"
            />
            <Reader v-show="!single || reading" ref="reader" :back="single" />
          </div>
        </template>
      </div>
      <Drawer v-if="ui.drawer && !panes.sidebarBeside" />
      <Composer v-if="compose.draft && !compose.docked" />
      <DeleteForever />
      <UpdateQuestion v-if="asking" @close="asking = false" />
      <CommandPalette v-if="ui.palette" @run="choose" />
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
    <Toasts
      :over-list="mailShown && panes.reading === 'below'"
      :over-reader="mailShown && covered"
    />
    <Tooltip />
  </div>
  <!--
    Always here, so that it also works in Settings, without the sidebar, without the mail and while
    nothing takes input.
  -->
  <p id="conversation-news" class="sr-only" role="status">{{ said }}</p>
  <p id="agent-news" class="sr-only" role="status">{{ agents.said }}</p>
  <p class="sr-only" role="status">{{ updates.news }}</p>
</template>
