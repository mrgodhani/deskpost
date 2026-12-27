<script setup lang="ts">
import { nextTick, onBeforeUnmount, ref, watch } from 'vue'

/** A button-triggered menu. Rendered at the end of the body so no container can clip it. */
const props = withDefaults(
  defineProps<{ label: string; align?: 'start' | 'end'; width?: number }>(),
  {
    align: 'start',
    width: 232,
  },
)
const open = defineModel<boolean>('open', { default: false })
const anchor = ref<HTMLElement>()
const panel = ref<HTMLElement>()
const at = ref({ left: 0, top: 0, max: 400 })

const items = () => [
  ...(panel.value?.querySelectorAll<HTMLElement>('[role^=menuitem]:not(:disabled), input') ?? []),
]

function place() {
  const r = anchor.value?.getBoundingClientRect()
  if (!r) return
  const left = props.align === 'end' ? r.right - props.width : r.left
  const height = panel.value?.scrollHeight ?? 0
  const above = r.bottom + 6 + height > innerHeight - 8 && r.top > innerHeight - r.bottom
  const max = (above ? r.top : innerHeight - r.bottom) - 14
  at.value = {
    left: Math.max(8, Math.min(innerWidth - props.width - 8, left)),
    top: above ? r.top - 6 - Math.min(height, max) : r.bottom + 6,
    max,
  }
}

function outside(event: Event) {
  const node = event.target as Node
  if (!panel.value?.contains(node) && !anchor.value?.contains(node)) open.value = false
}

function close(focus = true) {
  open.value = false
  if (focus) anchor.value?.querySelector<HTMLElement>('button')?.focus()
}

function keys(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    event.preventDefault()
    event.stopPropagation()
    return close()
  }
  if (event.key === 'Tab') return close(false)
  const list = items()
  const i = list.indexOf(document.activeElement as HTMLElement)
  const move: Record<string, number> = {
    ArrowDown: (i + 1) % list.length,
    ArrowUp: (i - 1 + list.length) % list.length,
    Home: 0,
    End: list.length - 1,
  }
  if (event.key in move && list.length) {
    event.preventDefault()
    list[move[event.key]!]?.focus()
  }
  event.stopPropagation()
}

watch(
  open,
  async (now) => {
    if (now) {
      await nextTick()
      place()
      await nextTick()
      place()
      items()[0]?.focus()
      document.addEventListener('pointerdown', outside, true)
      addEventListener('resize', place)
    } else stop()
  },
  { immediate: true },
)

function stop() {
  document.removeEventListener('pointerdown', outside, true)
  removeEventListener('resize', place)
}
onBeforeUnmount(stop)
</script>

<template>
  <span ref="anchor" class="contents-anchor inline-flex">
    <slot
      name="trigger"
      :open="open"
      :toggle="() => (open = !open)"
      :attrs="{ 'aria-haspopup': 'menu' as const, 'aria-expanded': open }"
    />
    <Teleport to="body">
      <div
        v-if="open"
        ref="panel"
        role="menu"
        :aria-label="label"
        class="pop-in fixed z-50 overflow-y-auto rounded-lg border border-line bg-raised p-1 shadow-pop"
        :style="{
          left: `${at.left}px`,
          top: `${at.top}px`,
          width: `${width}px`,
          maxHeight: `${at.max}px`,
        }"
        @keydown="keys"
        @click="($event.target as Element).closest('[role^=menuitem]') && close()"
      >
        <slot />
      </div>
    </Teleport>
  </span>
</template>
