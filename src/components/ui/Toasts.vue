<script setup lang="ts">
import { CircleAlert, X } from '@lucide/vue'
import { ref } from 'vue'
import { onFocusLost, restoreFocus } from '@/lib/focus'
import { useCompose } from '@/stores/compose'
import { useUi } from '@/stores/ui'

const ui = useUi()
const compose = useCompose()

const root = ref<HTMLElement>()
/** Its buttons go with the toast. A click on them leaves the focus where it was. */
onFocusLost(() => !!root.value?.contains(document.activeElement), restoreFocus)
</script>

<!--
  Sits over the list column, never over the reply or AI buttons in the reading pane. It moves up
  while a message is written in the floating window, whose Send button can reach over the list, and
  while the mailboxes are open over the mail, whose foot can offer an update or end a restart.
-->
<template>
  <div
    ref="root"
    class="pointer-events-none fixed left-[calc(var(--sidebar-width)+0.75rem)] z-60 flex w-[min(calc(var(--list-width)-1.5rem),22.25rem)] flex-col gap-2"
    :class="ui.drawer ? 'bottom-32' : compose.draft && !compose.docked ? 'bottom-20' : 'bottom-4'"
    role="status"
    aria-live="polite"
  >
    <div
      v-for="toast in ui.toasts"
      :key="toast.id"
      class="slide-up pointer-events-auto flex min-h-10 items-center gap-3 rounded-lg border border-line bg-raised py-1.5 pr-1.5 pl-3.5 text-base shadow-pop"
      @pointerenter="ui.hold(toast.id)"
      @pointerleave="ui.release(toast.id)"
      @focusin="ui.hold(toast.id)"
      @focusout="ui.release(toast.id)"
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
        @mousedown.prevent
        @click="ui.runAction(toast)"
      >
        {{ toast.action.label }}
      </button>
      <button
        type="button"
        aria-label="Dismiss"
        class="grid size-7 place-items-center rounded-md text-ink-3 hover:bg-hover hover:text-ink"
        @mousedown.prevent
        @click="ui.dismiss(toast.id)"
      >
        <X class="size-4" aria-hidden="true" />
      </button>
    </div>
  </div>
</template>
