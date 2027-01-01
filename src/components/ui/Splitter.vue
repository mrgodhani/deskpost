<script setup lang="ts">
import { computed, onBeforeUnmount } from 'vue'
import type { Size } from '@/lib/panes'
import { usePanes } from '@/stores/panes'

/**
 * The line on the right of a column, or under the list when the reading pane is below it. Drag it,
 * or focus it and use the arrow keys.
 */
const props = defineProps<{ size: Size; label: string; controls: string }>()
const panes = usePanes()
/** The line lies flat, and moves up and down. */
const flat = computed(() => props.size === 'listHeight')
const pixels = computed(() => panes.drawn(props.size))
const limits = computed(() => panes.limits(props.size))
const STEP = 16
const along = (event: PointerEvent) => (flat.value ? event.clientY : event.clientX)
let from: { at: number; pixels: number } | null = null

function start(event: PointerEvent) {
  if (event.button !== 0) return
  ;(event.currentTarget as Element).setPointerCapture(event.pointerId)
  from = { at: along(event), pixels: pixels.value }
  panes.dragging = props.size
}

function move(event: PointerEvent) {
  if (from) panes.resize(props.size, from.pixels + along(event) - from.at)
}

function stop(keep: boolean) {
  from = null
  panes.dragging = null
  if (keep) void panes.commit()
  else panes.cancel()
}

function keys(event: KeyboardEvent) {
  if (event.metaKey || event.ctrlKey || event.altKey) return
  if (event.key === 'Escape' && from) stop(false)
  else {
    const step = event.shiftKey ? STEP * 4 : STEP
    const next: Record<string, number> = {
      [flat.value ? 'ArrowUp' : 'ArrowLeft']: pixels.value - step,
      [flat.value ? 'ArrowDown' : 'ArrowRight']: pixels.value + step,
      Home: limits.value.min,
      End: limits.value.max,
    }
    if (from || !(event.key in next)) return
    panes.resize(props.size, next[event.key]!)
  }
  event.preventDefault()
  event.stopPropagation()
}

onBeforeUnmount(() => from && stop(false))
</script>

<template>
  <div class="relative z-10 shrink-0" :class="flat ? 'h-0' : 'w-0'">
    <div
      role="separator"
      tabindex="0"
      :aria-orientation="flat ? 'horizontal' : 'vertical'"
      :aria-label="label"
      :aria-controls="controls"
      :aria-valuenow="pixels"
      :aria-valuemin="limits.min"
      :aria-valuemax="limits.max"
      :aria-valuetext="`${pixels} pixels`"
      class="group absolute touch-none outline-none"
      :class="
        flat ? 'inset-x-0 -top-1 h-2 cursor-row-resize' : 'inset-y-0 -left-1 w-2 cursor-col-resize'
      "
      @pointerdown="start"
      @pointermove="move"
      @pointerup="from && stop(true)"
      @pointercancel="from && stop(false)"
      @dblclick="panes.save(size, null)"
      @keydown="keys"
      @keyup="!from && panes.commit()"
      @blur="!from && panes.commit()"
    >
      <!-- Waits a moment, so the line does not flash when the pointer only passes over it. -->
      <span
        class="absolute transition-colors group-hover:bg-field-line group-hover:delay-100 group-focus-visible:bg-accent-ink"
        :class="[
          flat ? 'inset-x-0 top-0.75 h-0.5' : 'inset-y-0 left-0.75 w-0.5',
          panes.dragging === size && 'bg-accent-ink!',
        ]"
      />
    </div>
  </div>
</template>
