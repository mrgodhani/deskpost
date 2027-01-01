<script setup lang="ts">
import { nextTick, onMounted, ref } from 'vue'
import { AI_LOG_PAGE, toAppError, useBackend } from '@/lib/api'
import { fileSize, fullDate } from '@/lib/format'
import type { AiLogEntry, AiTask, DataInfo } from '@/lib/types'
import { useSettings } from '@/stores/settings'
import { useUi } from '@/stores/ui'
import Btn from '../ui/Btn.vue'
import Modal from '../ui/Modal.vue'
import Switch from '../ui/Switch.vue'
import Row from './Row.vue'
import Section from './Section.vue'

const s = useSettings()
const ui = useUi()
const info = ref<DataInfo | null>(null)
const log = ref<AiLogEntry[]>([])
const more = ref(false)
const loading = ref(false)
const open = ref<number | null>(null)
const erasing = ref(false)
const typed = ref('')
const busy = ref(false)
/** What an erasure could not delete, in words. */
const left = ref('')
const TASK: Record<AiTask, string> = {
  summarize: 'Summary',
  draftReply: 'Reply draft',
  draftMessage: 'Message draft',
  categorize: 'Category',
}

onMounted(async () => {
  try {
    ;[info.value] = await Promise.all([useBackend().dataInfo(), older()])
  } catch (error) {
    ui.reportError(error)
  }
})

async function older() {
  if (loading.value) return
  loading.value = true
  try {
    const page = await useBackend().aiLog(log.value.at(-1)?.id ?? null)
    log.value = [...log.value, ...page]
    more.value = page.length === AI_LOG_PAGE
  } catch (error) {
    ui.reportError(error)
  } finally {
    loading.value = false
  }
}

const ANCHOR = 'sent-to-ai'
const clearing = ref(false)
const said = ref('')
async function clear() {
  busy.value = true
  try {
    await useBackend().clearAiLog()
    log.value = []
    more.value = false
    open.value = null
    clearing.value = false
    said.value = 'The list is cleared.'
    await nextTick()
    // The button that asked went with the list.
    document.getElementById(ANCHOR)?.focus()
  } catch (error) {
    ui.reportError(error)
  } finally {
    busy.value = false
  }
}
async function erase() {
  busy.value = true
  try {
    await useBackend().eraseAll()
    location.reload()
  } catch (error) {
    // The mail is gone all the same, and only the window still shows it.
    const { code, message } = toAppError(error)
    if (code === 'erase_incomplete') left.value = message
    else ui.reportError(error)
    busy.value = false
  }
}
const reload = () => location.reload()
</script>

<template>
  <Section title="Reading">
    <Row
      label="Load remote images automatically"
      note="Images from a sender’s server can reveal when you opened a message."
    >
      <Switch
        label="Load remote images automatically"
        :model-value="s.values.loadRemoteImages"
        @update:model-value="s.update({ loadRemoteImages: $event })"
      />
    </Row>
    <Row label="Check links before opening" note="Shows where a link really goes.">
      <Switch
        label="Check links before opening"
        :model-value="s.values.confirmLinks"
        @update:model-value="s.update({ confirmLinks: $event })"
      />
    </Row>
  </Section>

  <Section
    :anchor="ANCHOR"
    title="What was sent to AI"
    note="Every request of Deskpost’s own AI that carried mail or asked for a new message, with its full text. Stored only on this computer, until you clear this list or remove the account. What agents read is listed under Agents."
  >
    <template #action><Btn v-if="log.length" @click="clearing = true">Clear list</Btn></template>
    <p class="sr-only" role="status">{{ said }}</p>
    <ul v-if="log.length" class="border-t border-line">
      <li v-for="e in log" :key="e.id" class="border-b border-line">
        <button
          type="button"
          class="flex w-full items-center gap-4 px-1 py-2.5 text-left hover:bg-hover"
          :aria-expanded="open === e.id"
          @click="open = open === e.id ? null : e.id"
        >
          <span class="min-w-0 flex-1"
            ><span class="block truncate font-medium">{{ e.threadSubject || 'No subject' }}</span
            ><span class="block truncate" :class="e.ok ? 'text-ink-3' : 'text-danger'"
              >{{ TASK[e.task] }}, {{ e.model }}{{ e.automatic ? ', automatic' : ''
              }}{{ e.ok ? '' : `. Failed: ${e.error}` }}</span
            ></span
          >
          <time class="shrink-0 text-sm text-ink-3">{{ fullDate(e.at) }}</time>
        </button>
        <pre
          v-if="open === e.id"
          tabindex="0"
          class="selectable mb-3 max-h-72 overflow-auto rounded-md bg-sunken p-3 font-sans text-sm whitespace-pre-wrap text-ink-2 [overflow-wrap:anywhere]"
          >{{ e.payload }}</pre>
      </li>
    </ul>
    <Btn v-if="more" class="mt-3" :loading="loading" @click="older">Show older</Btn>
    <p v-if="!log.length" class="border-y border-line py-3 text-ink-3">Nothing is listed.</p>
  </Section>

  <Section
    title="Your data"
    note="Mail is stored in one encrypted file, so a copy of it alone cannot be read. Anyone who can use this computer as you can still open Deskpost. Attachments you save are ordinary files."
  >
    <Row label="Location"
      ><span class="selectable max-w-96 text-right text-ink-2 [overflow-wrap:anywhere]">{{
        info?.path
      }}</span></Row
    >
    <Row label="Size"
      ><span class="text-ink-2">{{ info ? fileSize(info.bytes) : '' }}</span></Row
    >
    <Row label="Usage data"><span class="text-ink-2">Deskpost collects none</span></Row>
    <Btn variant="danger" class="mt-4" @click="erasing = true"
      >Erase everything on this computer</Btn
    >
  </Section>

  <Modal
    v-if="clearing"
    title="Clear the list of what was sent to AI?"
    :busy="busy"
    @close="clearing = false"
  >
    <p class="px-5 pt-2 text-ink-2">
      This removes every entry, with the text that was sent, from this computer. It takes nothing
      back from a provider, and your mail stays as it is. This cannot be undone.
    </p>
    <div class="flex flex-wrap justify-end gap-2 p-5">
      <Btn :disabled="busy" @click="clearing = false">Keep the list</Btn
      ><Btn variant="danger" :loading="busy" @click="clear">Clear list</Btn>
    </div>
  </Modal>
  <Modal v-if="left" title="Not everything could be erased" @close="reload">
    <p class="px-5 pt-2 text-ink-2">{{ left }}</p>
    <div class="flex justify-end p-5"><Btn variant="primary" @click="reload">Continue</Btn></div>
  </Modal>
  <Modal
    v-else-if="erasing"
    title="Erase everything on this computer?"
    :busy="busy"
    @close="erasing = false"
  >
    <form class="p-5 pt-2" @submit.prevent="erase">
      <p class="text-ink-2">
        This removes all accounts, saved sign-ins, AI keys, stored mail, drafts, rules and settings,
        agent access and the list of what agents did, and any older mail file that was set aside.
        Mail at your providers is not touched.
      </p>
      <label for="erase" class="mt-4 mb-1 block font-medium">Type ERASE to confirm</label>
      <input id="erase" v-model="typed" class="field" autocomplete="off" spellcheck="false" />
      <div class="mt-5 flex flex-wrap justify-end gap-2">
        <Btn :disabled="busy" @click="erasing = false">Keep my data</Btn
        ><Btn type="submit" variant="danger" :loading="busy" :disabled="typed !== 'ERASE'"
          >Erase everything</Btn
        >
      </div>
    </form>
  </Modal>
</template>
