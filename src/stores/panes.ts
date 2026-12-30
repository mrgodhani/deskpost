import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { useBackend } from '@/lib/api'
import * as lib from '@/lib/panes'
import type { Pane, Size } from '@/lib/panes'
import type { ReadingPane } from '@/lib/types'
import { useSettings } from './settings'

export const usePanes = defineStore('panes', () => {
  const settings = useSettings()
  const windowWidth = ref(innerWidth)
  const windowHeight = ref(innerHeight)
  /** A size that is still being chosen. It is saved once, when the person lets go. */
  const draft = ref<{ size: Size; pixels: number } | null>(null)
  const dragging = ref<Size | null>(null)

  /** How many columns the window has room for, whatever is chosen. */
  const room = computed(() => lib.room(windowWidth.value))
  const sidebarBeside = computed(() =>
    lib.sidebarBeside(settings.values.sidebarHidden, windowWidth.value),
  )
  const height = computed(() => lib.paneHeight(windowHeight.value, useBackend().sample))
  const reading = computed(() =>
    lib.reading(settings.values.readingPane, windowWidth.value, height.value),
  )
  const fits = (choice: ReadingPane) => lib.fits(choice, windowWidth.value, height.value)

  /** What is saved, with the size that is being chosen in its place. */
  const chosen = computed(() => {
    const { sidebarWidth, listWidth, listHeight } = settings.values
    const saved = { sidebarWidth, listWidth, listHeight }
    if (draft.value) saved[lib.settingOf(draft.value.size)] = draft.value.pixels
    return saved
  })
  const widths = computed((): Record<Pane, number> =>
    lib.paneWidths(chosen.value, windowWidth.value, reading.value, sidebarBeside.value),
  )
  const wideList = computed(() => lib.wideList(widths.value.list))
  const senderWidth = computed(() => lib.senderWidth(widths.value.list))
  const listHeight = computed(() => lib.listHeight(chosen.value.listHeight, height.value))
  /** Only with the reading pane below the list is it less than the whole height. */
  const readerHeight = computed(() =>
    reading.value === 'below' ? height.value - listHeight.value : height.value,
  )
  /** The height for the list with its header, whether or not a conversation has its place now. */
  const listRoom = computed(() => (reading.value === 'below' ? listHeight.value : height.value))
  const short = computed(() =>
    lib.shortReader(reading.value, windowHeight.value, readerHeight.value),
  )
  const drawn = (size: Size) => (size === 'listHeight' ? listHeight.value : widths.value[size])
  const limits = (size: Size) =>
    size === 'listHeight'
      ? lib.listHeightLimits(height.value)
      : lib.paneLimits(size, windowWidth.value, sidebarBeside.value ? widths.value.sidebar : 0)

  function resize(size: Size, pixels: number) {
    const { min, max } = limits(size)
    const next = Math.round(Math.min(max, Math.max(min, pixels)))
    if (next !== drawn(size)) draft.value = { size, pixels: next }
  }

  /** `null` is the standard size, which follows that of the window. */
  async function save(size: Size, pixels: number | null) {
    draft.value = null
    const setting = lib.settingOf(size)
    if (settings.values[setting] !== pixels) await settings.update({ [setting]: pixels })
  }

  const commit = async () => draft.value && save(draft.value.size, draft.value.pixels)
  const cancel = () => (draft.value = null)
  function measure() {
    windowWidth.value = innerWidth
    windowHeight.value = innerHeight
  }

  return {
    room,
    sidebarBeside,
    reading,
    fits,
    widths,
    wideList,
    senderWidth,
    listHeight,
    listRoom,
    readerHeight,
    short,
    drawn,
    dragging,
    limits,
    resize,
    save,
    commit,
    cancel,
    measure,
  }
})
