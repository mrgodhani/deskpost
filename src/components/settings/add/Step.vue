<script setup lang="ts">
/** One of the things to do in order. Without a number it is the only one. */
defineProps<{ n?: number }>()
</script>

<template>
  <li v-if="n" class="flex gap-3">
    <span
      class="tabular grid size-5.5 shrink-0 place-items-center rounded-full bg-active text-sm font-semibold text-ink-2"
      >{{ n }}</span
    >
    <div class="min-w-0 flex-1"><slot /></div>
  </li>
  <div v-else><slot /></div>
</template>
