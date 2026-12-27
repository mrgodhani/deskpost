<script setup lang="ts">
defineProps<{ label: string; note?: string }>()
</script>

<template>
  <div class="flex min-h-13 items-center gap-6 border-b border-line py-2.5 first:border-t">
    <div class="min-w-0 flex-1">
      <p class="font-medium">{{ label }}</p>
      <p v-if="note" class="max-w-[62ch] text-ink-3">{{ note }}</p>
    </div>
    <slot />
  </div>
</template>
