<script setup lang="ts">
import { ref } from 'vue'
import { onFocusLost, restoreFocus } from '@/lib/focus'
import { useUpdates } from '@/stores/updates'

/** What can be done about an update. Without one, it is not there. */
const updates = useUpdates()

const root = ref<HTMLElement>()
/** Not on the button that took its place, or a second press would undo the first. */
onFocusLost(
  () => !!root.value?.contains(document.activeElement),
  () => (root.value ? root.value.focus() : restoreFocus()),
)
</script>

<template>
  <div
    v-if="updates.line"
    ref="root"
    role="group"
    aria-label="Updates"
    tabindex="-1"
    class="mb-1 flex flex-wrap items-center gap-x-2 rounded px-1.5 text-sm"
  >
    <span class="py-0.5">{{ updates.line.text }}</span>
    <button
      :key="updates.line.button"
      type="button"
      class="rounded py-0.5 font-medium text-ink underline underline-offset-2 hover:bg-hover"
      @click="updates.line.run"
    >
      {{ updates.line.button }}
    </button>
  </div>
</template>
