<script setup lang="ts">
import { computed } from 'vue'
import { useMail } from '@/stores/mail'
import Tick from '../ui/Tick.vue'

/**
 * Takes the place of the list header while conversations are selected. Its box
 * measures the same, so that no row moves.
 */
const mail = useMail()
const all = computed(() =>
  mail.threads.every((t) => mail.checked.has(t.id)) ? ('true' as const) : ('mixed' as const),
)
</script>

<template>
  <div class="border-b border-line bg-accent-soft px-3 pt-3 pb-2.5">
    <div class="flex h-9 items-center" data-tauri-drag-region>
      <!-- In line with the checkboxes and the names in the rows. -->
      <button
        type="button"
        role="checkbox"
        :aria-checked="all"
        aria-label="Select all shown"
        data-tip="Select all shown"
        class="mr-1.25 -ml-1.25 grid size-6 shrink-0 place-items-center rounded"
        @click="mail.toggleAll()"
      >
        <Tick :state="all === 'true' || all" />
      </button>
      <p class="tabular truncate font-semibold text-accent-ink">
        {{ mail.checked.size.toLocaleString() }} selected
      </p>
      <button
        type="button"
        class="-mr-1 ml-auto h-7 rounded-md px-2 text-sm font-medium text-accent-ink hover:bg-hover"
        @click="mail.checked = new Set()"
      >
        Clear
      </button>
    </div>
    <div class="mt-1.5 h-8" />
  </div>
</template>
