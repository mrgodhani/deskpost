<script setup lang="ts">
import { CircleAlert, X } from '@lucide/vue'
import { useUi } from '@/stores/ui'
import type { Toast } from '@/stores/ui'

const ui = useUi()

function run(toast: Toast) {
  ui.dismiss(toast.id)
  void toast.action?.run()
}
</script>

<!-- Sits over the list column, never over the reply or AI buttons in the reading pane. -->
<template>
  <div
    class="pointer-events-none fixed bottom-4 left-61 z-60 flex w-89 flex-col gap-2 max-lg:left-53 max-lg:w-66"
    role="status"
    aria-live="polite"
  >
    <div
      v-for="toast in ui.toasts"
      :key="toast.id"
      class="slide-up pointer-events-auto flex min-h-10 items-center gap-3 rounded-lg border border-line bg-raised py-1.5 pr-1.5 pl-3.5 text-base shadow-pop"
    >
      <CircleAlert
        v-if="toast.tone === 'error'"
        class="size-4 shrink-0 text-danger"
        aria-hidden="true"
      />
      <span class="selectable min-w-0 flex-1 py-1 [overflow-wrap:anywhere]">{{ toast.text }}</span>
      <button
        v-if="toast.action"
        type="button"
        class="h-7 rounded-md px-2 font-medium text-accent-ink hover:bg-hover"
        @click="run(toast)"
      >
        {{ toast.action.label }}
      </button>
      <button
        type="button"
        aria-label="Dismiss"
        class="grid size-7 place-items-center rounded-md text-ink-3 hover:bg-hover hover:text-ink"
        @click="ui.dismiss(toast.id)"
      >
        <X class="size-4" aria-hidden="true" />
      </button>
    </div>
  </div>
</template>
