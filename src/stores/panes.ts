import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { useBackend } from '@/lib/api'
import * as lib from '@/lib/panes'
import type { Pane } from '@/lib/panes'
import { useSettings } from './settings'

export const usePanes = defineStore('panes', () => {
  const settings = useSettings()
  const windowWidth = ref(innerWidth)
  const windowHeight = ref(innerHeight)
  /** A width that is still being chosen. It is saved once, when the person lets go. */
  const draft = ref<{ pane: Pane; width: number } | null>(null)
  const dragging = ref(false)

  /** How many columns the window has room for, whatever is chosen. */
  const room = computed(() => lib.room(windowWidth.value))
  const sidebarBeside = computed(() =>
    lib.sidebarBeside(settings.values.sidebarHidden, windowWidth.value),
  )
  const height = computed(() => lib.paneHeight(windowHeight.value, useBackend().sample))
  const reading = computed(() =>
    lib.reading(settings.values.readingPane, windowWidth.value, height.value),
  )

  const widths = computed((): Record<Pane, number> => {
    const { sidebarWidth, listWidth } = settings.values
    const saved = { sidebarWidth, listWidth }
    if (draft.value) saved[lib.PANES[draft.value.pane].setting] = draft.value.width
    return lib.paneWidths(saved, windowWidth.value, reading.value, sidebarBeside.value)
  })
  const limits = (pane: Pane) =>
    lib.paneLimits(pane, windowWidth.value, sidebarBeside.value ? widths.value.sidebar : 0)

  function resize(pane: Pane, width: number) {
    const { min, max } = limits(pane)
    const next = Math.round(Math.min(max, Math.max(min, width)))
    if (next !== widths.value[pane]) draft.value = { pane, width: next }
  }

  /** `null` is the standard width, which follows the size of the window. */
  async function save(pane: Pane, width: number | null) {
    draft.value = null
    const { setting } = lib.PANES[pane]
    if (settings.values[setting] !== width) await settings.update({ [setting]: width })
  }

  const commit = async () => draft.value && save(draft.value.pane, draft.value.width)
  const cancel = () => (draft.value = null)
  function measure() {
    windowWidth.value = innerWidth
    windowHeight.value = innerHeight
  }

  return {
    room,
    sidebarBeside,
    reading,
    widths,
    dragging,
    limits,
    resize,
    save,
    commit,
    cancel,
    measure,
  }
})
