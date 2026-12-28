<script setup lang="ts">
import { Download, FileText, Image as ImageIcon, Paperclip, Reply } from '@lucide/vue'
import { computed, onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { useBackend } from '@/lib/api'
import { fileSize, fullDate, initials, listDate, personName } from '@/lib/format'
import type { Attachment, Message, MessageFrame } from '@/lib/types'
import { useCompose } from '@/stores/compose'
import { useSettings } from '@/stores/settings'
import { useUi } from '@/stores/ui'
import IconBtn from '../ui/IconBtn.vue'

const props = defineProps<{ message: Message; expanded: boolean; only: boolean }>()
const emit = defineEmits<{ toggle: [] }>()
const ui = useUi()
const compose = useCompose()
const settings = useSettings()

const frame = ref<MessageFrame | null>(null)
const failed = ref(false)
const details = ref(false)
const plain = ref(false)

/** The sandboxed frame keeps its key presses to itself, so shortcuts stop there. */
const body = ref<HTMLIFrameElement>()
const inFrame = ref(false)
const check = () => setTimeout(() => (inFrame.value = document.activeElement === body.value))
onMounted(() => {
  addEventListener('blur', check)
  addEventListener('focus', check)
  addEventListener('focusin', check)
})

/**
 * The frame loads once the message is near the visible part, and stays. Building the frames of
 * a conversation with hundreds of unread messages at once keeps the window busy for seconds.
 */
const card = ref<HTMLElement>()
const near = ref(typeof IntersectionObserver === 'undefined')
let observer: IntersectionObserver | undefined
onMounted(() => {
  if (near.value || !card.value) return
  observer = new IntersectionObserver(
    (entries) => {
      if (!entries.some((entry) => entry.isIntersecting)) return
      near.value = true
      observer?.disconnect()
    },
    // The parent is the pane that scrolls. Without it as root, the margin would not count.
    { root: card.value.parentElement, rootMargin: '600px' },
  )
  observer.observe(card.value)
})
onBeforeUnmount(() => {
  observer?.disconnect()
  removeEventListener('blur', check)
  removeEventListener('focus', check)
  removeEventListener('focusin', check)
})

const files = computed(() => props.message.attachments.filter((a) => !a.inline))
/** Shown when an answer goes somewhere else than the From address. */
const replyTo = computed(() =>
  props.message.replyTo
    .map((a) => a.email)
    .filter((email) => email.toLowerCase() !== props.message.from.email.toLowerCase())
    .join(', '),
)
/** One line. Laying out the whole text of every collapsed message freezes a long conversation. */
const preview = computed(() => props.message.text.trimStart().slice(0, 500))
const showHtml = computed(() => props.message.hasHtml && !plain.value && !failed.value)

async function loadFrame(remote: boolean) {
  try {
    frame.value = await useBackend().messageFrame(props.message.id, remote)
  } catch (error) {
    failed.value = true
    ui.reportError(error)
  }
}
watch(
  () => [props.message.id, props.expanded && near.value] as const,
  ([, open], before) => {
    if (before && before[0] !== props.message.id) frame.value = null
    if (open && props.message.hasHtml && !frame.value)
      void loadFrame(settings.values.loadRemoteImages)
  },
  { immediate: true },
)

async function save(file: Attachment) {
  try {
    const path = await useBackend().saveAttachment(file.id)
    if (path) ui.toast(`Saved: ${path}`)
  } catch (error) {
    ui.reportError(error)
  }
}
</script>

<template>
  <article
    ref="card"
    class="border-b border-line last:border-b-0"
    :class="expanded && showHtml ? 'flex min-h-105 flex-1 flex-col' : ''"
    :aria-label="`Message from ${personName(message.from)}`"
  >
    <header class="flex items-start gap-3 px-8 py-4">
      <span
        class="grid size-8 shrink-0 place-items-center rounded-full bg-active text-sm font-semibold text-ink-2"
        aria-hidden="true"
        >{{ initials(message.from) }}</span
      >
      <div class="min-w-0 flex-1">
        <div class="flex items-baseline gap-2">
          <component
            :is="only ? 'span' : 'button'"
            class="truncate text-left font-semibold"
            :aria-expanded="only ? undefined : expanded"
            @click="!only && emit('toggle')"
            >{{ personName(message.from) }}</component
          >
          <span class="selectable truncate text-sm text-ink-3">{{
            message.from.name ? message.from.email : ''
          }}</span>
        </div>
        <button
          v-if="expanded"
          type="button"
          class="max-w-full truncate text-sm text-ink-3 hover:text-ink"
          :aria-expanded="details"
          @click="details = !details"
        >
          to {{ message.to.map(personName).join(', ') || 'undisclosed recipients'
          }}{{ message.cc.length ? `, cc ${message.cc.map(personName).join(', ')}` : '' }}
        </button>
        <p v-else class="truncate text-ink-3">{{ preview }}</p>
        <dl
          v-if="expanded && details"
          class="selectable mt-2 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1 text-sm"
        >
          <dt class="text-ink-3">From</dt>
          <dd class="break-all">{{ message.from.email }}</dd>
          <template v-if="replyTo"
            ><dt class="text-ink-3">Reply to</dt>
            <dd class="break-all">{{ replyTo }}</dd></template
          >
          <dt class="text-ink-3">To</dt>
          <dd class="break-all">{{ message.to.map((a) => a.email).join(', ') }}</dd>
          <template v-if="message.cc.length"
            ><dt class="text-ink-3">Cc</dt>
            <dd class="break-all">{{ message.cc.map((a) => a.email).join(', ') }}</dd></template
          >
          <dt class="text-ink-3">Date</dt>
          <dd>{{ fullDate(message.date) }}</dd>
        </dl>
      </div>
      <Paperclip
        v-if="!expanded && files.length"
        class="mt-1 size-3.5 text-ink-3"
        aria-hidden="true"
      />
      <time
        class="mt-0.5 shrink-0 text-sm text-ink-3"
        :datetime="new Date(message.date).toISOString()"
        :title="fullDate(message.date)"
        >{{ listDate(message.date) }}</time
      >
      <IconBtn
        v-if="expanded && !only"
        :icon="Reply"
        label="Reply to this message"
        class="-mt-1"
        @click="compose.respond('reply', message)"
      />
    </header>

    <template v-if="expanded">
      <div
        v-if="showHtml && frame && frame.blockedRemote > 0"
        class="mx-4 mb-3 flex items-center gap-3 rounded-md bg-sunken py-1.5 pr-1.5 pl-3 text-sm text-ink-2"
      >
        <ImageIcon class="size-4 shrink-0 text-ink-3" :stroke-width="1.75" aria-hidden="true" />
        <span class="flex-1"
          >Images are blocked. Loading them can tell the sender you opened this.</span
        >
        <button
          type="button"
          class="h-7 rounded-md px-2 font-medium text-accent-ink hover:bg-hover"
          @click="loadFrame(true)"
        >
          Load images
        </button>
      </div>

      <iframe
        v-if="showHtml && frame"
        ref="body"
        :src="frame.url ?? undefined"
        :srcdoc="frame.html ?? undefined"
        sandbox="allow-popups"
        referrerpolicy="no-referrer"
        :title="`Message from ${personName(message.from)}`"
        class="mx-4 mb-6 w-[calc(100%-2rem)] flex-1 rounded-lg border border-line bg-white"
      />
      <div
        v-else-if="!showHtml"
        class="selectable max-w-[72ch] px-8 pb-7 pl-19 text-md leading-relaxed whitespace-pre-wrap [overflow-wrap:anywhere]"
      >
        {{ message.text || 'This message has no text.' }}
      </div>
      <div v-else class="mx-4 mb-6 min-h-60 flex-1 rounded-lg bg-sunken" aria-busy="true" />

      <div v-if="message.hasHtml && !failed" class="mx-8 mb-5 flex items-baseline gap-4 text-sm">
        <button type="button" class="shrink-0 text-ink-3 hover:text-ink" @click="plain = !plain">
          {{ plain ? 'Show formatted message' : 'Show plain text' }}
        </button>
        <span class="text-ink-2" role="status">{{
          inFrame ? 'Shortcuts are paused inside the message. Click or Tab out to use them.' : ''
        }}</span>
      </div>

      <ul v-if="files.length" class="flex flex-wrap gap-2 px-8 pb-6 pl-19" aria-label="Attachments">
        <li v-for="f in files" :key="f.id">
          <button
            type="button"
            class="group flex h-11 max-w-96 items-center gap-2.5 rounded-md border border-line-strong px-3 text-left hover:bg-hover"
            :aria-label="`Save ${f.filename}, ${fileSize(f.size)}`"
            @click="save(f)"
          >
            <component
              :is="f.mimeType.startsWith('image/') ? ImageIcon : FileText"
              class="size-4 shrink-0 text-ink-3"
              :stroke-width="1.75"
              aria-hidden="true"
            />
            <span class="min-w-0"
              ><span class="block truncate text-sm font-medium">{{ f.filename }}</span
              ><span class="block text-xs text-ink-3">{{ fileSize(f.size) }}</span></span
            >
            <Download
              class="size-4 shrink-0 text-ink-3 group-hover:text-ink"
              :stroke-width="1.75"
              aria-hidden="true"
            />
          </button>
        </li>
      </ul>
    </template>
  </article>
</template>
