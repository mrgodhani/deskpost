<script setup lang="ts">
import { nextTick, onBeforeUnmount, onMounted, ref } from 'vue'
import Keys from './Keys.vue'

/** One tooltip for the window. Any element with data-tip gets it, on hover and on focus. */
const tip = ref<{ text: string; keys?: string; x: number; y: number } | null>(null)
const box = ref<HTMLElement>()
let timer: ReturnType<typeof setTimeout> | undefined
let warm = 0

function show(event: Event) {
  const el = (event.target as Element | null)?.closest?.<HTMLElement>('[data-tip]')
  if (!el) return
  if (event.type === 'focusin' && !el.matches(':focus-visible')) return
  clearTimeout(timer)
  const delay = Date.now() - warm < 400 ? 0 : 450
  timer = setTimeout(async () => {
    if (!el.isConnected || el.getAttribute('aria-expanded') === 'true') return
    const r = el.getBoundingClientRect()
    const below = r.bottom + 40 < innerHeight
    tip.value = {
      text: el.dataset.tip!,
      keys: el.dataset.keys,
      x: r.left + r.width / 2,
      y: below ? r.bottom + 6 : r.top - 34,
    }
    await nextTick()
    const width = box.value?.offsetWidth ?? 0
    if (tip.value)
      tip.value.x = Math.min(innerWidth - width / 2 - 8, Math.max(width / 2 + 8, tip.value.x))
  }, delay)
}

function hide() {
  clearTimeout(timer)
  if (tip.value) warm = Date.now()
  tip.value = null
}

const events = {
  pointerover: show,
  focusin: show,
  pointerout: hide,
  focusout: hide,
  pointerdown: hide,
  keydown: hide,
}
onMounted(() =>
  Object.entries(events).forEach(([name, fn]) => document.addEventListener(name, fn, true)),
)
onBeforeUnmount(() => {
  clearTimeout(timer)
  Object.entries(events).forEach(([name, fn]) => document.removeEventListener(name, fn, true))
})
</script>

<template>
  <div
    v-if="tip"
    ref="box"
    role="tooltip"
    class="pointer-events-none fixed z-60 flex h-7 -translate-x-1/2 items-center gap-2 rounded-md bg-raised px-2 text-sm font-medium whitespace-nowrap text-ink shadow-pop"
    :style="{ left: `${tip.x}px`, top: `${tip.y}px` }"
  >
    {{ tip.text }}
    <Keys v-if="tip.keys" :keys="tip.keys" />
  </div>
</template>
