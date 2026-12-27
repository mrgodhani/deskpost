<script setup lang="ts">
import { isSingleKey, keyParts } from '@/lib/commands'
import { useSettings } from '@/stores/settings'

defineProps<{ keys: string }>()
const settings = useSettings()
</script>

<template>
  <!-- A key that is switched off is not offered. -->
  <span
    v-if="settings.values.singleKeyShortcuts || !isSingleKey(keys)"
    class="inline-flex shrink-0 gap-0.5"
  >
    <kbd
      v-for="(part, i) in keyParts(keys)"
      :key="i"
      class="inline-flex h-4.5 min-w-4.5 items-center justify-center rounded border border-line-strong bg-sunken px-1 font-sans text-xs leading-none text-ink-2"
      >{{ part }}</kbd
    >
  </span>
</template>
