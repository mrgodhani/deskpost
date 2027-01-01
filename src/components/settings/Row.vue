<script setup lang="ts">
defineProps<{ label: string; note?: string }>()
</script>

<template>
  <div
    class="flex min-h-13 flex-wrap items-center gap-x-6 gap-y-2 border-b border-line py-2.5 first:border-t"
  >
    <div class="min-w-48 flex-1">
      <p class="font-medium">{{ label }}</p>
      <p v-if="note" class="max-w-[56ch] text-pretty text-ink-3">{{ note }}</p>
    </div>
    <slot />
  </div>
</template>
