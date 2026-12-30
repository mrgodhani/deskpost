<script setup lang="ts">
import { PanelsTopLeft } from '@lucide/vue'
import { ref, watch } from 'vue'
import type { ReadingPane, Settings } from '@/lib/types'
import { usePanes } from '@/stores/panes'
import { useSettings } from '@/stores/settings'
import IconBtn from '../ui/IconBtn.vue'
import Menu from '../ui/Menu.vue'
import MenuItem from '../ui/MenuItem.vue'

/** How the window is divided. Ticked is what is chosen, also while there is no room for it. */
const panes = usePanes()
const settings = useSettings()
const open = ref(false)
const button = ref<InstanceType<typeof IconBtn>>()
const PLACES: [ReadingPane, string][] = [
  ['right', 'On the right'],
  ['below', 'Below the list'],
  ['hidden', 'Hidden'],
]
const hint = (fits: boolean) => (fits ? undefined : 'Needs a larger window')

/** The button has the focus before anything moves, so that the list can see where it belongs. */
function close() {
  open.value = false
  ;(button.value?.$el as HTMLElement | undefined)?.focus()
}
function choose(choice: Partial<Settings>) {
  close()
  void settings.update(choice)
}
/** As when zooming with the menu open: the button may be elsewhere now. */
watch([() => panes.reading, () => panes.wideList], () => open.value && close())
</script>

<template>
  <Menu v-model:open="open" label="View" align="end" :width="304">
    <template #trigger="{ toggle, attrs }">
      <IconBtn ref="button" :icon="PanelsTopLeft" label="View" v-bind="attrs" @click="toggle" />
    </template>
    <div role="group" aria-label="Reading pane">
      <!-- The name of the group says the same. -->
      <p class="px-2 pt-1 pb-1.5 text-sm text-ink-3" aria-hidden="true">Reading pane</p>
      <MenuItem
        v-for="[place, name] in PLACES"
        :key="place"
        :checked="settings.values.readingPane === place"
        :hint="hint(panes.fits(place))"
        @click="choose({ readingPane: place })"
        >{{ name }}</MenuItem
      >
    </div>
    <div role="separator" class="my-1 h-px bg-line" />
    <MenuItem
      toggles
      :checked="!settings.values.sidebarHidden"
      :hint="hint(panes.room === 'three')"
      @click="choose({ sidebarHidden: !settings.values.sidebarHidden })"
      >Show sidebar</MenuItem
    >
  </Menu>
</template>
