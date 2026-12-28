<script setup lang="ts">
import { computed, ref } from 'vue'
import { onFocusLost } from '@/lib/focus'
import { relative } from '@/lib/format'
import type { UpdateOffer, UpdateState } from '@/lib/types'
import { useUpdates } from '@/stores/updates'
import Btn from './ui/Btn.vue'

/** `quiet` where another button is the one to press. */
defineProps<{ quiet?: boolean }>()

const updates = useUpdates()
const root = ref<HTMLElement>()
/** Most buttons go once they are pressed. The next Tab is then on the first new one. */
onFocusLost(
  () => !!root.value?.contains(document.activeElement),
  () => root.value?.focus(),
)

interface Button {
  label: string
  run: () => unknown
}
interface View {
  text: string
  primary?: Button
  others?: Button[]
}
const check = { label: 'Check for updates', run: updates.check }
const restart = { label: 'Restart to update', run: updates.restart }
const download = { label: 'Download', run: updates.openPage }
const notes = { label: 'Release notes', run: updates.openPage }

const OFFERS: Record<UpdateOffer, string> = {
  package: ' is available. Download the package and install it as you did this one.',
  location:
    ' is available, but Sortwren cannot replace itself where it is now. Move it to the Applications folder and open it there.',
  rights:
    ' is available, but your user account may not replace Sortwren. Ask an administrator of this Mac to install it.',
  unsigned: ' is available. Download it and replace Sortwren yourself.',
}

function describe({ place, version, status }: UpdateState): View {
  if (place === 'microsoftStore') return { text: 'The Microsoft Store keeps Sortwren up to date.' }
  if (place === 'snapStore') return { text: 'The Snap Store keeps Sortwren up to date.' }
  switch (status.type) {
    case 'unchecked':
      return { text: 'Not checked since Sortwren started.', primary: check }
    case 'checking':
      return { text: 'Checking for updates' }
    case 'upToDate':
      return {
        text: `Sortwren is up to date. Checked ${relative(status.checkedAt)}.`,
        others: [check, notes],
      }
    case 'downloading':
      return { text: `Downloading version ${status.version}`, others: [notes] }
    case 'ready':
      return {
        text: status.onQuit
          ? `Version ${status.version} is ready. It is installed when you restart Sortwren, or the next time you quit. Afterwards, an older version may not be able to open your mail.`
          : `Version ${status.version} is ready. It is installed when you restart Sortwren with the button below.`,
        primary: restart,
        others: [notes],
      }
    case 'waiting':
      return {
        text: 'Sortwren restarts when your message has left. Until then you can still undo sending.',
        others: [{ label: 'Do not restart', run: updates.cancelRestart }],
      }
    case 'installing':
      return { text: 'Installing. Sortwren restarts by itself.' }
    case 'available':
      return { text: `Version ${status.version}${OFFERS[status.offer]}`, primary: download }
    case 'macTooOld':
      return {
        text: `Version ${status.version} needs macOS ${status.needs} or later. You can go on using the version you have, but it gets no more fixes.`,
      }
    case 'noAnswer':
      return {
        text: 'Sortwren could not get an answer from GitHub. Nothing has changed. Check your connection, then try again.',
        primary: check,
      }
    case 'notGenuine':
      return {
        text: 'The download could not be confirmed as a genuine Sortwren update, so it was not installed. Your version has not changed. Try again later.',
        others: [check],
      }
    case 'notInstalled':
      return {
        text: status.oldApp
          ? `Version ${status.version} could not be installed, and version ${version} could not be put back in its place. Your mail has not changed. Before you quit, move Sortwren back from this folder:`
          : `Version ${status.version} could not be installed. You still have version ${version}, and your mail has not changed.`,
        primary: status.ready ? restart : { ...check, label: 'Try again' },
        others: [download],
      }
  }
}

const status = computed(() => updates.state?.status)
const view = computed(() => updates.state && describe(updates.state))
const oldApp = computed(() => status.value?.type === 'notInstalled' && status.value.oldApp)
</script>

<template>
  <div
    v-if="view"
    ref="root"
    role="group"
    aria-label="Updates"
    tabindex="-1"
    class="rounded outline-offset-4"
  >
    <p class="max-w-[62ch] text-ink-2">{{ view.text }}</p>
    <p
      v-if="oldApp"
      class="selectable mt-2 rounded-md bg-sunken p-2.5 text-sm break-all text-ink-2"
    >
      {{ oldApp }}
    </p>
    <div
      v-if="status?.type === 'downloading'"
      role="progressbar"
      :aria-label="view.text"
      :aria-valuenow="status.percent"
      class="mt-3 h-1.5 max-w-sm overflow-hidden rounded bg-active"
    >
      <div class="h-full bg-ink-3" :style="{ width: `${status.percent}%` }" />
    </div>
    <div v-if="view.primary || view.others" class="mt-3 flex flex-wrap gap-2">
      <Btn
        v-if="view.primary"
        :key="view.primary.label"
        :variant="quiet ? 'secondary' : 'primary'"
        @click="view.primary.run"
        >{{ view.primary.label }}</Btn
      >
      <Btn v-for="b in view.others" :key="b.label" @click="b.run">{{ b.label }}</Btn>
    </div>
  </div>
</template>
