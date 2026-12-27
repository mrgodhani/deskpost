<script setup lang="ts">
import type { CategoryColor } from '@/lib/types'

defineProps<{ color: CategoryColor | null }>()
</script>

<template>
  <span
    class="dot inline-block size-2.25 shrink-0 rounded-full"
    :class="color ? '' : 'border-[1.5px] border-ink-3'"
    :style="color ? { background: `var(--${color})` } : undefined"
    aria-hidden="true"
  />
</template>
