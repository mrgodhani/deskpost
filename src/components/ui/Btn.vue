<script setup lang="ts">
import { LoaderCircle } from '@lucide/vue'

withDefaults(
  defineProps<{
    variant?: 'primary' | 'secondary' | 'ghost' | 'danger'
    type?: 'button' | 'submit'
    loading?: boolean
    disabled?: boolean
  }>(),
  { variant: 'secondary', type: 'button' },
)

const looks = {
  // High contrast modes drop the fill, so an edge has to show that it is a button.
  primary: 'bg-accent text-on-accent hover:bg-accent-hover forced-colors:border',
  secondary: 'border border-line-strong bg-surface text-ink hover:bg-hover active:bg-active',
  ghost: 'text-ink-2 hover:bg-hover hover:text-ink active:bg-active',
  danger:
    'border border-line-strong bg-surface text-danger hover:border-danger hover:bg-danger-soft',
}
</script>

<template>
  <button
    :type="type"
    :disabled="disabled || loading"
    :aria-busy="loading || undefined"
    class="inline-flex h-8 shrink-0 items-center justify-center gap-1.5 rounded-md px-3 text-base font-medium whitespace-nowrap transition-colors disabled:pointer-events-none disabled:opacity-55 [&_svg]:size-4 [&_svg]:shrink-0"
    :class="looks[variant]"
  >
    <LoaderCircle v-if="loading" class="animate-spin" aria-hidden="true" />
    <slot />
  </button>
</template>
