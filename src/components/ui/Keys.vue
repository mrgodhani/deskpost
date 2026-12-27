<script setup lang="ts">
import { keyParts } from '@/lib/commands'

defineProps<{ keys: string }>()
</script>

<template>
  <span class="inline-flex shrink-0 gap-0.5">
    <kbd
      v-for="(part, i) in keyParts(keys)"
      :key="i"
      class="inline-flex h-4.5 min-w-4.5 items-center justify-center rounded border border-line-strong bg-sunken px-1 font-sans text-xs leading-none text-ink-2"
      >{{ part }}</kbd
    >
  </span>
</template>
