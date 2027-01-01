<script setup lang="ts">
import { COMMANDS, isMac, type CommandGroup, type CommandInfo } from '@/lib/commands'
import { useSettings } from '@/stores/settings'
import Keys from '../ui/Keys.vue'

const settings = useSettings()

const groups = Object.values(COMMANDS as Record<string, CommandInfo>).reduce((map, c) => {
  if (c.keys) map.set(c.group, [...(map.get(c.group) ?? []), c])
  return map
}, new Map<CommandGroup, CommandInfo[]>())
</script>

<template>
  <p v-if="!settings.values.singleKeyShortcuts" class="mb-5 text-ink-3">
    Single-key shortcuts are turned off. Those with {{ isMac ? '⌘' : 'Ctrl' }} still work. Turn
    single keys on under General.
  </p>
  <div class="columns-2 gap-10 max-lg:columns-1">
    <section v-for="[group, list] in groups" :key="group" class="mb-7 break-inside-avoid">
      <h2 class="mb-1.5 font-semibold">{{ group }}</h2>
      <dl>
        <div
          v-for="c in list"
          :key="c.label"
          class="flex min-h-8 items-center border-b border-line"
        >
          <dt class="flex-1 text-ink-2">{{ c.label }}</dt>
          <dd><Keys :keys="c.keys!" /></dd>
        </div>
      </dl>
    </section>
  </div>
</template>
