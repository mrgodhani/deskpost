<script setup lang="ts">
import { computed } from 'vue'
import { fullDate, listDate, personName } from '@/lib/format'
import type { Draft } from '@/lib/types'
import { useCompose } from '@/stores/compose'
import { useMail } from '@/stores/mail'
import { usePanes } from '@/stores/panes'
import Btn from '../ui/Btn.vue'
import MailboxesButton from './MailboxesButton.vue'

/** Drafts and the outbox: messages that have not left yet. */
const mail = useMail()
const compose = useCompose()
const panes = usePanes()
const outbox = computed(() => mail.place === 'scheduled')
const mine = (d: Draft) => !mail.accountId || d.accountId === mail.accountId
const drafts = computed(() => compose.drafts.filter(mine))
const items = computed(() => compose.scheduled.filter((o) => mine(o.draft)))
const names = (d: Draft) => d.to.map(personName).join(', ') || 'No recipient'
</script>

<template>
  <main
    class="flex min-w-0 flex-1 flex-col bg-surface outline-none"
    :aria-label="outbox ? 'Outbox' : 'Drafts'"
    tabindex="-1"
  >
    <header
      class="border-b border-line px-8 pt-4 pb-3"
      :class="!panes.sidebarBeside && 'titlebar-inset'"
      data-tauri-drag-region
    >
      <div class="flex items-center gap-2">
        <MailboxesButton />
        <h1 class="text-lg font-semibold tracking-tight">{{ outbox ? 'Outbox' : 'Drafts' }}</h1>
      </div>
      <p class="text-ink-3">
        {{
          outbox
            ? 'Scheduled messages are sent while Deskpost is open, or the next time you open it.'
            : 'Kept on this computer until you send them.'
        }}
      </p>
    </header>
    <div class="min-h-0 flex-1 overflow-y-auto">
      <ul v-if="outbox && items.length">
        <li
          v-for="o in items"
          :key="o.id"
          class="flex items-center gap-4 border-b border-line px-8 py-3"
        >
          <div class="min-w-0 flex-1">
            <p class="truncate font-medium">{{ o.draft.subject || 'No subject' }}</p>
            <p class="truncate text-ink-3">To {{ names(o.draft) }}</p>
            <p v-if="o.status === 'failed'" class="mt-1 text-danger">Not sent. {{ o.error }}</p>
          </div>
          <time v-if="o.status !== 'failed'" class="shrink-0 text-sm text-ink-2">{{
            fullDate(o.sendAt)
          }}</time>
          <Btn @click="compose.cancel(o.id)">{{
            o.status === 'failed' ? 'Review and resend' : 'Cancel and edit'
          }}</Btn>
        </li>
      </ul>
      <ul v-else-if="!outbox && drafts.length">
        <li v-for="d in drafts" :key="d.id" class="border-b border-line">
          <button
            type="button"
            class="flex w-full items-center gap-4 px-8 py-3 text-left hover:bg-hover"
            @click="compose.open(d)"
          >
            <span class="w-44 shrink-0 truncate font-medium">{{ names(d) }}</span>
            <!-- The mark gives way to the subject in a narrow window, and takes its space along. -->
            <span v-if="d.writtenBy" class="-mr-4 flex max-w-50 min-w-0 overflow-hidden text-ink-3"
              ><span class="mr-2 truncate">By {{ d.writtenBy }}</span></span
            >
            <span class="min-w-0 flex-[1_0_3.5rem] truncate"
              ><span>{{ d.subject || 'No subject' }}</span
              ><span class="ml-2 text-ink-3">{{ d.body }}</span></span
            >
            <time class="shrink-0 text-sm text-ink-3">{{ listDate(d.updatedAt) }}</time>
          </button>
        </li>
      </ul>
      <div v-else class="px-8 py-20 text-center">
        <p class="font-medium">{{ outbox ? 'Nothing waiting to send' : 'No drafts' }}</p>
        <p class="mt-1 text-ink-3">
          {{
            outbox
              ? 'Use the clock beside Send to schedule a message.'
              : 'Messages you start are saved here as you type.'
          }}
        </p>
        <Btn class="mt-4" @click="compose.create()">New message</Btn>
      </div>
    </div>
  </main>
</template>
