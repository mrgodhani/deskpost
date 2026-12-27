<script setup lang="ts">
import { Check, Minus } from '@lucide/vue'

/** The box of a checkbox in the list. The button around it has the role and the name. */
defineProps<{ state: boolean | 'mixed' }>()
</script>

<template>
  <span
    class="grid size-4.5 place-items-center rounded border"
    :class="state ? 'border-accent-ink bg-accent text-on-accent' : 'border-field-line bg-surface'"
  >
    <component
      :is="state === 'mixed' ? Minus : Check"
      v-if="state"
      class="size-3"
      :stroke-width="3"
      aria-hidden="true"
    />
  </span>
</template>
