<script setup lang="ts">
import { CircleAlert, X } from '@lucide/vue'
import { computed, onBeforeUnmount, ref, watch } from 'vue'
import { onFocusLost, restoreFocus } from '@/lib/focus'
import { clearOf, type Span } from '@/lib/panes'
import { useCompose } from '@/stores/compose'
import { usePanes } from '@/stores/panes'
import { useUi } from '@/stores/ui'

const props = defineProps<{
  /** The list is above the reading pane. */
  overList?: boolean
  /** The open conversation has the place of the list. */
  overReader?: boolean
}>()
const ui = useUi()
const panes = usePanes()
const compose = useCompose()
/** A message is written in the floating window. That reaches over the list above a reading pane. */
const floating = computed(() => !!compose.draft && !compose.docked)
const raised = computed(() => props.overList && !floating.value)
/** The buttons of the conversation are under it, or beside the floating window. */
const clears = computed(() => props.overReader || (props.overList && floating.value))

const root = ref<HTMLElement>()
/** Its buttons go with the toast. A click on them leaves the focus where it was. */
onFocusLost(() => !!root.value?.contains(document.activeElement), restoreFocus)

/** How much higher than its usual place it is, so that it covers no button of the conversation. */
const lift = ref(0)
let frame = 0

/** What is to stay in view, without the part that is scrolled away. */
function visible(el: Element): Span[] {
  let { top, bottom } = el.getBoundingClientRect()
  for (let at = el.parentElement; at; at = at.parentElement) {
    if (at.scrollHeight <= at.clientHeight) continue
    const box = at.getBoundingClientRect()
    top = Math.max(top, box.top)
    bottom = Math.min(bottom, box.bottom)
  }
  return bottom > top ? [{ from: innerHeight - bottom, to: innerHeight - top }] : []
}

/**
 * Measured again in every frame while a message is over a conversation: its buttons move when it
 * is scrolled, when formatted mail gets its height and when the AI panel opens.
 */
function place() {
  cancelAnimationFrame(frame)
  const box = root.value
  if (!box || !clears.value || !ui.toasts.length) {
    lift.value = 0
    return
  }
  // Without the lift, as these leave out a transform.
  const start = innerHeight - box.offsetTop - box.offsetHeight
  const spans = (which: string) => [...document.querySelectorAll(which)].flatMap(visible)
  // With little room, as when zoomed far in, Send and the ways to reply come first.
  const all = spans('[data-clear]')
  const first = spans('[data-clear=first]')
  const from = (others: Span[], at: number) => clearOf(others, at, box.offsetHeight, innerHeight)
  // It stays where it is while it is clear there, and so does not go up and down with the page.
  const now = start + lift.value
  if (!lift.value || from(all, now) !== now)
    lift.value = (from(all, start) ?? from(first, start) ?? start) - start
  frame = requestAnimationFrame(place)
}
watch(() => [ui.toasts, clears.value], place, { flush: 'post' })
onBeforeUnmount(() => cancelAnimationFrame(frame))
</script>

<!--
  Sits over the list, never over the reply or AI buttons in the reading pane. Where a conversation
  has the place of the list, it stands above those buttons. It moves up while a message is written
  in the floating window, whose Send button can reach over the list, and while the mailboxes are
  open over the mail, whose foot can offer an update or end a restart.
-->
<template>
  <div
    ref="root"
    class="pointer-events-none fixed left-[calc(var(--sidebar-width)+0.75rem)] z-60 flex w-[min(calc(var(--list-width)-1.5rem),22.25rem)] flex-col gap-2"
    :class="ui.drawer ? 'bottom-32' : floating ? 'bottom-20' : 'bottom-4'"
    :style="{
      bottom: raised ? `calc(${panes.readerHeight}px + 1rem)` : undefined,
      transform: lift ? `translateY(${-lift}px)` : undefined,
    }"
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
