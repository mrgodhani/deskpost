<script setup lang="ts">
import { computed, nextTick, onBeforeUnmount, ref, useSlots, watch } from 'vue'
import { isFocusFree, restoreFocus, type MenuPoint } from '@/lib/focus'
import { useUi } from '@/stores/ui'

/**
 * A menu on a button, or at a point of the window. Rendered at the end of the
 * body so no container can clip it.
 */
const props = withDefaults(
  defineProps<{
    label: string
    align?: 'start' | 'end'
    width?: number
    /** With room for this width, the form stands beside the items. They keep the width above. */
    wide?: number
    /** Opens here, without a button. It then closes when anything under it moves. */
    from?: MenuPoint
  }>(),
  {
    align: 'start',
    width: 232,
  },
)
const open = defineModel<boolean>('open', { default: false })
const slots = useSlots()
const ui = useUi()
/** A menu may hold only menu items. With a form under it, the whole thing is a small dialog. */
const framed = computed(() => !!slots.footer)
/** Around the button. Without one it is hidden, so it makes no gap between its neighbours. */
const anchor = ref<HTMLElement>()
const panel = ref<HTMLElement>()
const at = ref({ left: 0, top: 0, max: 400, width: props.width })
const beside = computed(() => at.value.width !== props.width)

const widthNow = () => (props.wide && props.wide <= innerWidth - 16 ? props.wide : props.width)

const items = () => [
  ...(panel.value?.querySelectorAll<HTMLElement>('[role^=menuitem]:not(:disabled)') ?? []),
]
const fields = () => [
  ...(panel.value?.querySelectorAll<HTMLElement>(
    '[data-menu-footer] :is(input, button, select, textarea):not(:disabled, [tabindex="-1"])',
  ) ?? []),
]

const holdsFocus = () => !!panel.value?.contains(document.activeElement)

/** The top left corner goes to the point, and the menu to its other side where it does not fit. */
function placeAt({ x, y }: MenuPoint) {
  const max = innerHeight - 16
  // The height of the content leaves out the border.
  const height = Math.min((panel.value?.scrollHeight ?? 0) + 2, max)
  const fit = (point: number, size: number, room: number) =>
    Math.max(8, Math.min(room - size - 8, point + size > room - 8 ? point - size : point))
  const width = widthNow()
  at.value = { left: fit(x, width, innerWidth), top: fit(y, height, innerHeight), max, width }
}

function place() {
  if (props.from) return placeAt(props.from)
  const r = anchor.value?.getBoundingClientRect()
  if (!r) return
  const width = widthNow()
  const left = props.align === 'end' ? r.right - width : r.left
  const height = panel.value?.scrollHeight ?? 0
  const above = r.bottom + 6 + height > innerHeight - 8 && r.top > innerHeight - r.bottom
  const max = (above ? r.top : innerHeight - r.bottom) - 14
  at.value = {
    left: Math.max(8, Math.min(innerWidth - width - 8, left)),
    top: above ? r.top - 6 - Math.min(height, max) : r.bottom + 6,
    max,
    width,
  }
}

function outside(event: Event) {
  const node = event.target as Node
  if (!panel.value?.contains(node) && !anchor.value?.contains(node)) open.value = false
}

function resized() {
  if (props.from) open.value = false
  else place()
}

/** With no button, the focus goes back as the menu closes, whatever closed it. */
function close() {
  open.value = false
  anchor.value?.querySelector<HTMLElement>('button')?.focus()
}

function clicked(event: MouseEvent) {
  // The item may have closed this menu and opened another before the click gets here.
  if (props.from && event.currentTarget !== panel.value) return
  if ((event.target as Element).closest('[role^=menuitem]')) close()
}

function keys(event: KeyboardEvent) {
  if (event.key === 'Escape') {
    event.preventDefault()
    event.stopPropagation()
    return close()
  }
  const list = items()
  const i = list.indexOf(document.activeElement as HTMLElement)
  if (event.key === 'Tab') {
    // Between the items and the form, Tab moves as it would anywhere.
    if (framed.value) {
      const stops = [i >= 0 ? list[i]! : list[0], ...fields()]
      const at = stops.indexOf(document.activeElement as HTMLElement)
      const next = stops[at + (event.shiftKey ? -1 : 1)]
      event.stopPropagation()
      if (next) {
        event.preventDefault()
        return next.focus()
      }
    }
    // Focus goes back to the button first, so Tab carries on from there.
    return close()
  }
  // In a field, the arrows belong to the field.
  if (i < 0 && document.activeElement !== panel.value && framed.value)
    return event.stopPropagation()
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

// A new point moves a menu that is open.
watch(
  [open, () => props.from],
  async ([now]) => {
    if (!now) {
      stop()
      // Before the redraw, so the menu still has the focus unless it has moved on.
      if (holdsFocus()) props.from?.focus()
      return
    }
    await nextTick()
    place()
    await nextTick()
    // It can have closed again meanwhile.
    if (!panel.value) return
    place()
    items()[0]?.focus()
    document.addEventListener('pointerdown', outside, true)
    addEventListener('resize', resized)
    if (!props.from) return
    document.addEventListener('scroll', outside, true)
    // A click in a message goes to its frame. Only the window losing the focus tells.
    addEventListener('blur', leave)
  },
  { immediate: true },
)

function leave() {
  open.value = false
}
function stop() {
  document.removeEventListener('pointerdown', outside, true)
  document.removeEventListener('scroll', outside, true)
  removeEventListener('resize', resized)
  removeEventListener('blur', leave)
}
onBeforeUnmount(() => {
  stop()
  if (!holdsFocus()) return
  // A button goes with the menu, so the focus cannot go back to it.
  void nextTick(() => {
    if (isFocusFree()) props.from?.focus()
    restoreFocus()
  })
})
</script>

<template>
  <span ref="anchor" class="contents-anchor" :class="$slots.trigger ? 'inline-flex' : 'hidden'">
    <slot
      name="trigger"
      :open="open"
      :toggle="() => (open = !open)"
      :attrs="{
        'aria-haspopup': framed ? ('dialog' as const) : ('menu' as const),
        'aria-expanded': open,
      }"
    />
    <Teleport to="body">
      <div
        v-if="open"
        ref="panel"
        :role="framed ? 'dialog' : 'menu'"
        :aria-label="label"
        tabindex="-1"
        :inert="ui.blocked"
        class="pop-in outline-none fixed z-50 overflow-y-auto rounded-lg border border-line bg-raised p-1 shadow-pop"
        :style="{
          left: `${at.left}px`,
          top: `${at.top}px`,
          width: `${at.width}px`,
          maxHeight: `${at.max}px`,
        }"
        @keydown="keys"
        @click="clicked"
        @contextmenu.prevent.stop
      >
        <!-- The items are as wide as alone: without the padding and the border of the panel. -->
        <div
          v-if="framed"
          :class="beside ? 'grid' : ''"
          :style="beside ? { gridTemplateColumns: `${width - 10}px minmax(0, 1fr)` } : undefined"
        >
          <div role="menu" :aria-label="label">
            <slot />
          </div>
          <div data-menu-footer :class="beside ? 'contents' : ''">
            <slot name="footer" :beside="beside" />
          </div>
        </div>
        <slot v-else />
      </div>
    </Teleport>
  </span>
</template>
