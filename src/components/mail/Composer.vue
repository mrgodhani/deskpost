<script setup lang="ts">
import { Clock, Paperclip, PenLine, Trash2, X } from '@lucide/vue'
import { computed, nextTick, onBeforeUnmount, ref, watch } from 'vue'
import { useBackend } from '@/lib/api'
import { isKeyOf } from '@/lib/commands'
import { restoreFocus } from '@/lib/focus'
import { fileSize } from '@/lib/format'
import { useCompose } from '@/stores/compose'
import { useMail } from '@/stores/mail'
import { useUi } from '@/stores/ui'
import Btn from '../ui/Btn.vue'
import IconBtn from '../ui/IconBtn.vue'
import Keys from '../ui/Keys.vue'
import AddressField from './AddressField.vue'
import AiDraft from './AiDraft.vue'
import TimeMenu from './TimeMenu.vue'

defineProps<{ docked?: boolean }>()
const compose = useCompose()
const mail = useMail()
const ui = useUi()
/** Read before the composer takes the focus. */
const opener = document.activeElement
const root = ref<HTMLElement>()
onBeforeUnmount(() => {
  // It only moves, between the reading pane and its own window.
  if (compose.draft && root.value?.contains(document.activeElement)) compose.recalled = true
  void nextTick(() => compose.draft || restoreFocus(opener))
})
const to = ref<InstanceType<typeof AddressField>>()
const cc = ref<InstanceType<typeof AddressField>>()
const bcc = ref<InstanceType<typeof AddressField>>()
const body = ref<HTMLTextAreaElement>()
const more = ref(
  !!(compose.draft?.cc.length || compose.draft?.bcc.length) ||
    !!(compose.typed.cc || compose.typed.bcc),
)
const warning = ref('')
const writing = ref(false)
/** AI is asked for the text. Its panel takes the place of the footer, so there is one Send. */
const asking = ref(false)
/** A docked reply keeps sender and subject folded away so the original stays in view. */
const full = ref(false)

const draft = computed(() => compose.draft!)
const title = computed(
  () =>
    ({ new: 'New message', reply: 'Reply', replyAll: 'Reply to all', forward: 'Forward' })[
      draft.value.kind
    ],
)
const status = computed(
  () =>
    ({ idle: '', saving: 'Saving', saved: 'Saved on this computer', failed: 'Not saved' })[
      compose.saved
    ],
)
const mentions = computed(() =>
  /\b(attach(ed|ment|ments)?|enclosed)\b/i.test(draft.value.body.split(/\n>|\n-- /)[0] ?? ''),
)

/** Another message took the place of this one. */
watch(
  () => compose.draft,
  () => (asking.value = false),
)
watch(
  () => compose.recalled,
  async (now) => {
    if (!now) return
    compose.recalled = false
    await nextTick()
    body.value?.focus()
  },
  { immediate: true },
)
watch(
  () => compose.fresh,
  async (now) => {
    if (!now) return
    compose.fresh = false
    const { cc, bcc, to: known } = draft.value
    more.value = !!(cc.length || bcc.length)
    warning.value = ''
    await nextTick()
    if (known.length) {
      body.value?.focus()
      body.value?.setSelectionRange(0, 0)
      if (body.value) body.value.scrollTop = 0
    } else to.value?.focus()
  },
  { immediate: true },
)
watch(
  () =>
    compose.draft && [
      draft.value.to,
      draft.value.cc,
      draft.value.bcc,
      draft.value.subject,
      draft.value.body,
      draft.value.accountId,
      draft.value.attachments,
    ],
  (now, before) => {
    if (now && before) {
      warning.value = ''
      compose.touch()
    }
  },
  { deep: true },
)

async function attach() {
  try {
    const files = await useBackend().pickAttachments()
    draft.value.attachments = [...draft.value.attachments, ...files]
  } catch (error) {
    ui.reportError(error)
  }
}

/** Puts a draft above what is there already, such as the signature, and replaces nothing. */
async function insert(text: string) {
  const rest = draft.value.body.trim() ? draft.value.body.replace(/^\n*/, '\n\n') : ''
  draft.value.body = text + rest
  asking.value = false
  await nextTick()
  body.value?.focus()
  body.value?.setSelectionRange(0, 0)
  if (body.value) body.value.scrollTop = 0
}

async function send(at: number | null = null) {
  const valid = [to, cc, bcc].map((f) => f.value?.commit() ?? true).every(Boolean)
  if (!valid) return
  await nextTick() // Lets a recipient just added settle, or it would clear the warning below.
  const d = draft.value
  if (!d.to.length && !d.cc.length && !d.bcc.length) {
    warning.value = 'Add at least one recipient.'
    return to.value?.focus()
  }
  const missing = [
    !d.subject.trim() && 'has no subject',
    mentions.value && !d.attachments.length && 'mentions an attachment, but none is added',
  ].filter(Boolean)
  if (missing.length && !warning.value) {
    warning.value = `This message ${missing.join(' and ')}. Send again to send it anyway.`
    return
  }
  void compose.send(at)
}

function keys(e: KeyboardEvent) {
  // The palette opens over everything. Every other key is for the message.
  if (isKeyOf('palette', e)) return
  if (e.key === 'Enter' && (e.metaKey || e.ctrlKey)) {
    e.preventDefault()
    send()
  } else if (e.key === 'Escape') void compose.close()
  e.stopPropagation()
}
</script>

<template>
  <section
    ref="root"
    class="flex flex-col"
    :class="
      docked
        ? 'h-[46%] min-h-[min(23rem,65%)] shrink-0 border-t border-line-strong bg-surface short:min-h-0 short:flex-1'
        : 'slide-up fixed right-5 bottom-5 z-30 h-[min(38rem,calc(100vh-5rem))] w-[min(42rem,calc(100vw-var(--sidebar-width)-2.5rem))] rounded-xl border border-line-strong bg-raised shadow-pop'
    "
    :role="docked ? 'region' : 'dialog'"
    :aria-label="title"
    :aria-describedby="draft.writtenBy ? 'compose-written-by' : undefined"
    @keydown="keys"
  >
    <header class="flex h-11 shrink-0 items-center gap-2 border-b border-line pr-2 pl-5">
      <h2 class="font-semibold">{{ title }}</h2>
      <span
        class="text-sm"
        :class="compose.saved === 'failed' ? 'text-danger' : 'text-ink-3'"
        role="status"
        >{{ status }}</span
      >
      <IconBtn :icon="X" label="Save and close" class="ml-auto" @click="compose.close()" />
    </header>

    <div class="flex min-h-0 flex-1 flex-col overflow-y-auto px-5">
      <div
        v-if="mail.accounts.length > 1 && (!docked || full)"
        class="flex h-10 shrink-0 items-center gap-1.5 border-b border-line"
      >
        <label for="compose-from" class="w-14 text-ink-3">From</label>
        <select
          id="compose-from"
          v-model="draft.accountId"
          class="h-7 flex-1 rounded bg-transparent text-ink"
          :disabled="draft.kind !== 'new'"
        >
          <option v-for="a in mail.accounts" :key="a.id" :value="a.id">
            {{ a.displayName }} ({{ a.email }})
          </option>
        </select>
      </div>
      <AddressField
        ref="to"
        v-model="draft.to"
        :typed="compose.typed.to"
        @typed="compose.typed.to = $event"
        label="To"
      >
        <button
          v-if="docked && !full"
          type="button"
          class="rounded px-1.5 text-sm text-ink-3 hover:text-ink"
          @click="full = more = true"
        >
          Cc, Bcc and subject
        </button>
        <button
          v-else-if="!more"
          type="button"
          class="rounded px-1.5 text-sm text-ink-3 hover:text-ink"
          @click="more = true"
        >
          Cc and Bcc
        </button>
      </AddressField>
      <template v-if="more">
        <AddressField
          ref="cc"
          v-model="draft.cc"
          :typed="compose.typed.cc"
          @typed="compose.typed.cc = $event"
          label="Cc"
        />
        <AddressField
          ref="bcc"
          v-model="draft.bcc"
          :typed="compose.typed.bcc"
          @typed="compose.typed.bcc = $event"
          label="Bcc"
        />
      </template>
      <div
        v-if="!docked || full"
        class="flex h-10 shrink-0 items-center gap-1.5 border-b border-line focus-within:border-accent-ink"
      >
        <label for="compose-subject" class="w-14 text-ink-3">Subject</label>
        <input
          id="compose-subject"
          v-model="draft.subject"
          class="h-7 flex-1 bg-transparent font-medium outline-none"
        />
      </div>
      <textarea
        ref="body"
        v-model="draft.body"
        class="min-h-32 flex-1 resize-none bg-transparent py-4 text-md leading-relaxed outline-none"
        aria-label="Message"
        @focus="writing = true"
        @blur="writing = false"
      />
      <p
        v-if="draft.sourceMessageId"
        class="shrink-0 border-t border-line py-2.5 text-sm text-ink-3"
      >
        {{
          draft.kind === 'forward'
            ? 'The original message and its attachments are added when you send.'
            : draft.writtenBy
              ? `The original message is quoted below this reply when you send, as it arrived. Sortwren adds it. ${draft.writtenBy} did not write it.`
              : 'The original message is quoted below your reply when you send.'
        }}
      </p>
      <ul
        v-if="draft.attachments.length"
        class="flex shrink-0 flex-wrap gap-1.5 pb-3"
        aria-label="Attachments"
      >
        <li
          v-for="f in draft.attachments"
          :key="f.path"
          class="flex h-8 max-w-64 items-center gap-2 rounded-md bg-sunken pl-2.5 text-sm"
        >
          <Paperclip class="size-3.5 shrink-0 text-ink-3" aria-hidden="true" /><span
            class="truncate"
            >{{ f.filename }}</span
          ><span class="text-ink-3">{{ fileSize(f.size) }}</span>
          <button
            type="button"
            class="grid size-7 place-items-center rounded text-ink-3 hover:text-ink"
            :aria-label="`Remove ${f.filename}`"
            @click="draft.attachments = draft.attachments.filter((x) => x !== f)"
          >
            <X class="size-3.5" aria-hidden="true" />
          </button>
        </li>
      </ul>
    </div>

    <!-- Not in the part that scrolls: it is there for as long as Send is. -->
    <p
      v-if="draft.writtenBy"
      id="compose-written-by"
      class="shrink-0 border-t border-line px-5 py-2 text-sm text-ink-2 [overflow-wrap:anywhere]"
    >
      Written by {{ draft.writtenBy }}. Check who it goes to and what it says before you send.
    </p>
    <p
      v-if="warning"
      class="shrink-0 border-t border-line bg-warn-soft px-5 py-2 text-sm text-warn"
      role="alert"
    >
      {{ warning }}
    </p>
    <!-- The message has no box, so the line under it shows where the typing goes. -->
    <AiDraft v-if="asking" :draft="draft" @close="asking = false" @use="insert" />
    <footer
      v-show="!asking"
      data-clear="first"
      class="flex h-13 shrink-0 items-center gap-1 border-t px-3"
      :class="writing ? 'border-accent-ink' : 'border-line'"
    >
      <Btn variant="primary" class="mr-1 ml-1" :loading="compose.sending" @click="send()">Send</Btn>
      <TimeMenu
        v-slot="{ toggle, attrs }"
        label="Send later"
        action="Schedule"
        note="Sent while Sortwren is open, or the next time you open it."
        @pick="send"
      >
        <IconBtn :icon="Clock" label="Send later" v-bind="attrs" @click="toggle" />
      </TimeMenu>
      <IconBtn :icon="Paperclip" label="Attach files" @click="attach" />
      <Btn v-if="draft.kind === 'new'" variant="ghost" @click="asking = true"
        ><PenLine aria-hidden="true" />Draft with AI</Btn
      >
      <span class="ml-2 flex items-center gap-1.5 text-sm text-ink-3"
        ><Keys keys="Mod+↵" /> to send</span
      >
      <IconBtn :icon="Trash2" label="Discard draft" class="ml-auto" @click="compose.discard()" />
    </footer>
  </section>
</template>
