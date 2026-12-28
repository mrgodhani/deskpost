<script setup lang="ts">
import { computed, ref } from 'vue'
import { onFocusLost, restoreFocus } from '@/lib/focus'
import { useUpdates } from '@/stores/updates'

/** Only for what the user can do something about now. The rest is in About. */
const updates = useUpdates()
const line = computed(() => {
  const status = updates.state?.status
  switch (status?.type) {
    case 'ready':
      return {
        text: `Version ${status.version} is ready`,
        button: 'Restart to update',
        run: updates.restart,
      }
    case 'available':
      if (status.offer === 'changed') return null
      return {
        text: `Version ${status.version} is available`,
        button: 'Download',
        run: updates.openPage,
      }
    case 'waiting':
      return {
        text: 'Sortwren restarts when your message has left',
        button: 'Do not restart',
        run: updates.cancelRestart,
      }
    default:
      return null
  }
})

const root = ref<HTMLElement>()
/** Not on the button that took its place, or a second press would undo the first. */
onFocusLost(
  () => !!root.value?.contains(document.activeElement),
  () => (root.value ? root.value.focus() : restoreFocus()),
)
</script>

<template>
  <div
    v-if="line"
    ref="root"
    role="group"
    aria-label="Updates"
    tabindex="-1"
    class="mb-1 flex flex-wrap items-center gap-x-2 rounded px-1.5 text-sm"
  >
    <span class="py-0.5">{{ line.text }}</span>
    <button
      :key="line.button"
      type="button"
      class="rounded py-0.5 font-medium text-ink underline underline-offset-2 hover:bg-hover"
      @click="line.run"
    >
      {{ line.button }}
    </button>
  </div>
</template>
