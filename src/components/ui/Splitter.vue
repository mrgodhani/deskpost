<script setup lang="ts">
import { computed, onBeforeUnmount } from 'vue'
import type { Pane } from '@/lib/panes'
import { usePanes } from '@/stores/panes'

/** The line on the right of a column. Drag it, or focus it and use the arrow keys. */
const props = defineProps<{ pane: Pane; label: string; controls: string }>()
const panes = usePanes()
const width = computed(() => panes.widths[props.pane])
const limits = computed(() => panes.limits(props.pane))
const STEP = 16
let from: { x: number; width: number } | null = null

function start(event: PointerEvent) {
  if (event.button !== 0) return
  ;(event.currentTarget as Element).setPointerCapture(event.pointerId)
  from = { x: event.clientX, width: width.value }
  panes.dragging = true
}

function move(event: PointerEvent) {
  if (from) panes.resize(props.pane, from.width + event.clientX - from.x)
}

function stop(keep: boolean) {
  from = null
  panes.dragging = false
  if (keep) void panes.commit()
  else panes.cancel()
}

function keys(event: KeyboardEvent) {
  if (event.metaKey || event.ctrlKey || event.altKey) return
  if (event.key === 'Escape' && from) stop(false)
  else {
    const step = event.shiftKey ? STEP * 4 : STEP
    const next: Record<string, number> = {
      ArrowLeft: width.value - step,
      ArrowRight: width.value + step,
      Home: limits.value.min,
      End: limits.value.max,
    }
    if (from || !(event.key in next)) return
    panes.resize(props.pane, next[event.key]!)
  }
  event.preventDefault()
  event.stopPropagation()
}

onBeforeUnmount(() => from && stop(false))
</script>

<template>
  <div class="relative z-10 w-0 shrink-0">
    <div
      role="separator"
      tabindex="0"
      aria-orientation="vertical"
      :aria-label="label"
      :aria-controls="controls"
      :aria-valuenow="width"
      :aria-valuemin="limits.min"
      :aria-valuemax="limits.max"
      :aria-valuetext="`${width} pixels`"
      class="group absolute inset-y-0 -left-1 w-2 cursor-col-resize touch-none outline-none"
      @pointerdown="start"
      @pointermove="move"
      @pointerup="from && stop(true)"
      @pointercancel="from && stop(false)"
      @dblclick="panes.save(pane, null)"
      @keydown="keys"
      @keyup="!from && panes.commit()"
      @blur="!from && panes.commit()"
    >
      <!-- Waits a moment, so the line does not flash when the pointer only passes over it. -->
      <span
        class="absolute inset-y-0 left-0.75 w-0.5 transition-colors group-hover:bg-field-line group-hover:delay-100 group-focus-visible:bg-accent-ink"
        :class="panes.dragging && from && 'bg-accent-ink!'"
      />
    </div>
  </div>
</template>
