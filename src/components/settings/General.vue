<script setup lang="ts">
import { Monitor, Moon, Sun } from '@lucide/vue'
import { computed } from 'vue'
import { isMac } from '@/lib/commands'
import { READING_PLACES, roomHint, settingOf, sizeChoices, type Size } from '@/lib/panes'
import { usePanes } from '@/stores/panes'
import { useSettings } from '@/stores/settings'
import Switch from '../ui/Switch.vue'
import Row from './Row.vue'
import Section from './Section.vue'

const s = useSettings()
const panes = usePanes()
const themes = [
  ['system', 'System', Monitor],
  ['light', 'Light', Sun],
  ['dark', 'Dark', Moon],
] as const
const densities = [
  ['comfortable', 'Comfortable'],
  ['compact', 'Compact'],
] as const
const sidebar = [
  [false, 'Shown'],
  [true, 'Hidden'],
] as const
const DRAG = 'You can also drag the line beside a column. Double-click it for the standard width.'
const DRAG_DOWN =
  'You can also drag the line under the list. Double-click it for the standard height.'
/** The same choice as dragging a line, for anyone who cannot drag. Only sizes the layout uses. */
const sizes = computed(() => {
  const { readingPane, sidebarHidden } = s.values
  const rows: { size: Size; label: string; note?: string }[] = []
  if (!sidebarHidden) rows.push({ size: 'sidebar', label: 'Sidebar width', note: DRAG })
  if (readingPane === 'right')
    rows.push({
      size: 'list',
      label: 'Conversation list width',
      // Once is enough for both columns.
      note: sidebarHidden ? DRAG : undefined,
    })
  if (readingPane === 'below')
    rows.push({ size: 'listHeight', label: 'Conversation list height', note: DRAG_DOWN })
  return rows
})
const seg =
  'inline-flex h-7 items-center gap-1.5 rounded px-3 font-medium text-ink-3 hover:text-ink aria-pressed:bg-raised aria-pressed:text-ink aria-pressed:shadow-xs'
</script>

<template>
  <Section title="Appearance">
    <Row label="Theme">
      <div class="flex rounded-md bg-sunken p-0.5" role="group" aria-label="Theme">
        <button
          v-for="[value, text, icon] in themes"
          :key="value"
          type="button"
          :class="seg"
          :aria-pressed="s.values.theme === value"
          @click="s.update({ theme: value })"
        >
          <component :is="icon" class="size-4" :stroke-width="1.75" aria-hidden="true" />{{ text }}
        </button>
      </div>
    </Row>
    <Row label="List density" note="Compact hides the preview line so more conversations fit.">
      <div class="flex rounded-md bg-sunken p-0.5" role="group" aria-label="List density">
        <button
          v-for="[value, text] in densities"
          :key="value"
          type="button"
          :class="seg"
          :aria-pressed="s.values.density === value"
          @click="s.update({ density: value })"
        >
          {{ text }}
        </button>
      </div>
    </Row>
    <!-- A button says so by itself too, as a screen reader does not read the note with it. -->
    <Row label="Reading pane" :note="roomHint(panes.fits(s.values.readingPane))">
      <div class="flex rounded-md bg-sunken p-0.5" role="group" aria-label="Reading pane">
        <button
          v-for="[value, text] in READING_PLACES"
          :key="value"
          type="button"
          :class="seg"
          :aria-pressed="s.values.readingPane === value"
          :aria-description="roomHint(panes.fits(value))"
          @click="s.update({ readingPane: value })"
        >
          {{ text }}
        </button>
      </div>
    </Row>
    <Row label="Sidebar" :note="roomHint(s.values.sidebarHidden || panes.room === 'three')">
      <div class="flex rounded-md bg-sunken p-0.5" role="group" aria-label="Sidebar">
        <button
          v-for="[hidden, text] in sidebar"
          :key="text"
          type="button"
          :class="seg"
          :aria-pressed="s.values.sidebarHidden === hidden"
          :aria-description="roomHint(hidden || panes.room === 'three')"
          @click="s.update({ sidebarHidden: hidden })"
        >
          {{ text }}
        </button>
      </div>
    </Row>
    <Row v-for="r in sizes" :key="r.size" :label="r.label" :note="r.note">
      <div class="flex rounded-md bg-sunken p-0.5" role="group" :aria-label="r.label">
        <button
          v-for="[text, pixels] in sizeChoices(r.size)"
          :key="text"
          type="button"
          :class="seg"
          :aria-pressed="s.values[settingOf(r.size)] === pixels"
          @click="panes.save(r.size, pixels)"
        >
          {{ text }}
        </button>
      </div>
    </Row>
  </Section>
  <Section title="Zoom">
    <Row
      label="Text and controls size"
      :note="`Press ${isMac ? '⌘' : 'Ctrl'} with + or − to make everything larger or smaller.`"
    />
  </Section>
  <Section title="Keyboard">
    <Row
      label="Single-key shortcuts"
      note="Keys such as R, E and J act on their own. Turn this off if you use voice input or press keys by accident. Shortcuts with Ctrl or ⌘ keep working."
    >
      <Switch
        label="Single-key shortcuts"
        :model-value="s.values.singleKeyShortcuts"
        @update:model-value="s.update({ singleKeyShortcuts: $event })"
      />
    </Row>
  </Section>
  <Section title="Mail">
    <Row label="Time to undo sending" note="Messages wait this long before they leave.">
      <select
        class="field w-36!"
        aria-label="Time to undo sending"
        :value="s.values.undoSendSeconds"
        @change="s.update({ undoSendSeconds: Number(($event.target as HTMLSelectElement).value) })"
      >
        <option :value="0">Send at once</option>
        <option v-for="n in [5, 10, 20, 30]" :key="n" :value="n">{{ n }} seconds</option>
      </select>
    </Row>
    <Row
      label="Keep mail from the last"
      note="Older mail stays with your provider. Raising this downloads more at the next check."
    >
      <select
        class="field w-36!"
        aria-label="Keep mail from the last"
        :value="s.values.syncDays"
        @change="s.update({ syncDays: Number(($event.target as HTMLSelectElement).value) })"
      >
        <option :value="30">30 days</option>
        <option :value="90">90 days</option>
        <option :value="365">1 year</option>
        <option :value="3650">10 years</option>
      </select>
    </Row>
    <Row
      label="Notify me about new mail"
      note="Shows the sender and subject, using your system's notifications."
    >
      <Switch
        label="Notify me about new mail"
        :model-value="s.values.notifications"
        @update:model-value="s.update({ notifications: $event })"
      />
    </Row>
  </Section>
</template>
