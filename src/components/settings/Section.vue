<script setup lang="ts">
defineProps<{
  title: string
  note?: string
  /** An id for the heading, where something has to lead to it. The focus can then be put there. */
  anchor?: string
}>()
</script>

<template>
  <section class="mt-9 first:mt-0">
    <!-- With a note beside it, the button goes below when there is no room for both. -->
    <div class="flex flex-wrap items-end gap-x-4 gap-y-2">
      <div class="min-w-0 flex-1" :class="note && 'basis-64'">
        <h2
          :id="anchor"
          :tabindex="anchor ? -1 : undefined"
          class="rounded-sm text-md font-semibold"
        >
          {{ title }}
        </h2>
        <p v-if="note" class="mt-0.5 max-w-[56ch] text-pretty text-ink-3">{{ note }}</p>
      </div>
      <slot name="action" />
    </div>
    <div class="mt-3"><slot /></div>
  </section>
</template>
