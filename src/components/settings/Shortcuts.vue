<script setup lang="ts">
import { COMMANDS, type CommandGroup, type CommandInfo } from '@/lib/commands'
import Keys from '../ui/Keys.vue'

const groups = Object.values(COMMANDS as Record<string, CommandInfo>).reduce((map, c) => {
  if (c.keys) map.set(c.group, [...(map.get(c.group) ?? []), c])
  return map
}, new Map<CommandGroup, CommandInfo[]>())
</script>

<template>
  <div class="columns-2 gap-10 max-lg:columns-1">
    <section v-for="[group, list] in groups" :key="group" class="mb-7 break-inside-avoid">
      <h3 class="mb-1.5 font-semibold">{{ group }}</h3>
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
