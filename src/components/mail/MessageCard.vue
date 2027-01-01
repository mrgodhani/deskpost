<script setup lang="ts">
import { ChevronDown, Download, FileText, Image as ImageIcon, Paperclip, Reply } from '@lucide/vue'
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
/** As in the list, where the paperclip has no words of its own either. */
const spoken = computed(() =>
  [
    personName(props.message.from),
    listDate(props.message.date),
    !props.expanded && files.value.length && 'has attachments',
  ]
    .filter(Boolean)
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
    <!--
      The whole header opens and closes the message. What has a use of its own lies above that
      button (`relative`). The fill shows where a click opens or closes.
    -->
    <header
      class="relative flex flex-wrap items-start gap-x-3 px-8 pt-4 transition-colors has-[[data-toggle]:hover]:bg-hover"
      :class="expanded ? 'mb-2 pb-2' : 'pb-4'"
    >
      <button
        v-if="!only"
        type="button"
        data-toggle
        class="absolute inset-0 outline-offset-[-2px]"
        :aria-expanded="expanded"
        :aria-label="spoken"
        @click="emit('toggle')"
      />
      <span
        class="grid size-8 shrink-0 place-items-center rounded-full bg-active text-sm font-semibold text-ink-2"
        aria-hidden="true"
        >{{ initials(message.from) }}</span
      >
      <div class="min-w-0 flex-1">
        <div class="flex items-baseline gap-2">
          <!-- However long the name is, it leaves room for the address, which tells who it really is. -->
          <span
            class="shrink-0 truncate font-semibold"
            :class="message.from.name ? 'max-w-2/3' : 'max-w-full'"
            :aria-hidden="only ? undefined : true"
            >{{ personName(message.from) }}</span
          >
          <span class="truncate text-sm text-ink-3" :class="expanded && 'selectable relative'">{{
            message.from.name ? message.from.email : ''
          }}</span>
        </div>
        <button
          v-if="expanded"
          type="button"
          class="relative -my-0.5 max-w-full truncate py-0.5 text-sm text-ink-3 hover:text-ink"
          :aria-expanded="details"
          @click="details = !details"
        >
          to {{ message.to.map(personName).join(', ') || 'undisclosed recipients'
          }}{{ message.cc.length ? `, cc ${message.cc.map(personName).join(', ')}` : '' }}
        </button>
        <p v-else class="truncate text-ink-3">{{ preview }}</p>
      </div>
      <Paperclip
        v-if="!expanded && files.length"
        class="mt-1 size-3.5 text-ink-3"
        aria-hidden="true"
      />
      <!--
        It appears where a closed header takes clicks, so the second of a double click that opens
        the message must not start a reply.
      -->
      <IconBtn
        v-if="expanded && !only"
        :icon="Reply"
        label="Reply to this message"
        class="relative -mt-1"
        @click="(event: MouseEvent) => event.detail < 2 && compose.respond('reply', message)"
      />
      <!-- Above the button for its tooltip, so it passes the click on. -->
      <time
        :data-toggle="only ? undefined : ''"
        :aria-hidden="only ? undefined : true"
        class="relative mt-0.5 shrink-0 text-sm text-ink-3"
        :datetime="new Date(message.date).toISOString()"
        :title="fullDate(message.date)"
        v-on="only ? {} : { click: () => emit('toggle') }"
        >{{ listDate(message.date) }}</time
      >
      <!-- Turning lifts it above the button, where it would take the click. -->
      <ChevronDown
        v-if="!only"
        class="pointer-events-none mt-1 size-4 shrink-0 text-ink-3 transition-transform"
        :class="expanded && 'rotate-180'"
        aria-hidden="true"
      />
      <dl
        v-if="expanded && details"
        class="selectable relative mt-2 grid basis-full grid-cols-[auto_1fr] gap-x-4 gap-y-1 pl-11 text-sm [overflow-wrap:anywhere]"
      >
        <dt class="text-ink-3">From</dt>
        <dd>{{ message.from.email }}</dd>
        <template v-if="replyTo"
          ><dt class="text-ink-3">Reply to</dt>
          <dd>{{ replyTo }}</dd></template
        >
        <dt class="text-ink-3">To</dt>
        <dd>{{ message.to.map((a) => a.email).join(', ') }}</dd>
        <template v-if="message.cc.length"
          ><dt class="text-ink-3">Cc</dt>
          <dd>{{ message.cc.map((a) => a.email).join(', ') }}</dd></template
        >
        <dt class="text-ink-3">Date</dt>
        <dd>{{ fullDate(message.date) }}</dd>
      </dl>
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
