<script setup lang="ts">
defineProps<{ title: string; note?: string }>()
</script>

<template>
  <section class="mt-9 first:mt-0">
    <div class="flex items-end gap-4">
      <div class="min-w-0 flex-1">
        <h2 class="text-md font-semibold">{{ title }}</h2>
        <p v-if="note" class="mt-0.5 max-w-[68ch] text-ink-3">{{ note }}</p>
      </div>
      <slot name="action" />
    </div>
    <div class="mt-3"><slot /></div>
  </section>
</template>
