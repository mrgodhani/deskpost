import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { PANES, paneLayout, paneLimits, paneWidths, type Pane } from '@/lib/panes'
import { useSettings } from './settings'

export const usePanes = defineStore('panes', () => {
  const settings = useSettings()
  const windowWidth = ref(innerWidth)
  /** A width that is still being chosen. It is saved once, when the person lets go. */
  const draft = ref<{ pane: Pane; width: number } | null>(null)
  const dragging = ref(false)

  const layout = computed(() => paneLayout(windowWidth.value))

  /** A sidebar that is not beside the list takes no width. */
  const widths = computed((): Record<Pane, number> => {
    if (layout.value === 'two') return { sidebar: 0, list: PANES.list.min }
    if (layout.value === 'one') return { sidebar: 0, list: windowWidth.value }
    const { sidebarWidth, listWidth } = settings.values
    const saved = { sidebarWidth, listWidth }
    if (draft.value) saved[PANES[draft.value.pane].setting] = draft.value.width
    return paneWidths(saved, windowWidth.value)
  })
  const limits = (pane: Pane) => paneLimits(pane, windowWidth.value, widths.value.sidebar)

  function resize(pane: Pane, width: number) {
    const { min, max } = limits(pane)
    const next = Math.round(Math.min(max, Math.max(min, width)))
    if (next !== widths.value[pane]) draft.value = { pane, width: next }
  }

  /** `null` is the standard width, which follows the size of the window. */
  async function save(pane: Pane, width: number | null) {
    draft.value = null
    const { setting } = PANES[pane]
    if (settings.values[setting] !== width) await settings.update({ [setting]: width })
  }

  const commit = async () => draft.value && save(draft.value.pane, draft.value.width)
  const cancel = () => (draft.value = null)
  const measure = () => (windowWidth.value = innerWidth)

  return { layout, widths, dragging, limits, resize, save, commit, cancel, measure }
})
