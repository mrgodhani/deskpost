<script setup lang="ts">
import { Monitor, Moon, Sun } from '@lucide/vue'
import { isMac } from '@/lib/commands'
import { PANES, type Pane } from '@/lib/panes'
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
/** The same choice as dragging the line beside a column, for anyone who cannot drag. */
const columns: { pane: Pane; label: string; note?: string; wide: number }[] = [
  {
    pane: 'sidebar',
    label: 'Sidebar width',
    note: 'You can also drag the line beside a column. Double-click it for the standard width.',
    wide: 288,
  },
  { pane: 'list', label: 'Conversation list width', wide: 480 },
]
const sizes = (pane: Pane, wide: number) =>
  [
    ['Narrow', PANES[pane].min],
    ['Standard', null],
    ['Wide', wide],
  ] as const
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
    <Row v-for="c in columns" :key="c.pane" :label="c.label" :note="c.note">
      <div class="flex rounded-md bg-sunken p-0.5" role="group" :aria-label="c.label">
        <button
          v-for="[text, width] in sizes(c.pane, c.wide)"
          :key="text"
          type="button"
          :class="seg"
          :aria-pressed="s.values[PANES[c.pane].setting] === width"
          @click="panes.save(c.pane, width)"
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
