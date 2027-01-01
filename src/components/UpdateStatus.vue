<script setup lang="ts">
import { computed, ref } from 'vue'
import { onFocusLost } from '@/lib/focus'
import type { UpdateState } from '@/lib/types'
import { oldAppOf, updateText } from '@/lib/updates'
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
const check = { label: 'Check for updates', run: updates.check }
const restart = { label: 'Restart to update', run: updates.restart }
const download = { label: 'Download', run: updates.openPage }
const notes = { label: 'Release notes', run: updates.openPage }

function choices({ status }: UpdateState): { primary?: Button; others?: Button[] } {
  if (!updates.canCheck) return {}
  switch (status.type) {
    case 'unchecked':
    case 'noAnswer':
      return { primary: check }
    case 'upToDate':
      return { others: [check, notes] }
    case 'downloading':
      return { others: [notes] }
    case 'ready':
      return { primary: restart, others: [notes] }
    case 'waiting':
      return { others: [{ label: 'Do not restart', run: updates.cancelRestart }] }
    case 'available':
      // The app on the disk is another one already. Only opening it helps.
      return status.offer === 'changed' ? {} : { primary: download }
    case 'notGenuine':
      return { others: [check] }
    case 'notInstalled':
      // Without an app in its place, neither a restart nor a new download can help.
      if (status.oldApp) return { others: [download] }
      return {
        primary: status.ready ? restart : { ...check, label: 'Try again' },
        others: [download],
      }
    default:
      return {}
  }
}

const status = computed(() => updates.state?.status)
const view = computed(
  () =>
    updates.state && {
      text: updateText(updates.state),
      oldApp: oldAppOf(updates.state),
      ...choices(updates.state),
    },
)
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
    <p class="max-w-[56ch] text-ink-2">{{ view.text }}</p>
    <p
      v-if="view.oldApp"
      class="selectable mt-2 rounded-md bg-sunken p-2.5 text-sm break-all text-ink-2"
    >
      {{ view.oldApp }}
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
