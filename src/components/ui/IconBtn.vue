<script setup lang="ts">
import { computed, type Component } from 'vue'
import { COMMANDS, type CommandId, type CommandInfo } from '@/lib/commands'

const props = withDefaults(
  defineProps<{
    icon: Component
    /** Accessible name and tooltip. Taken from the command when omitted. */
    label?: string
    command?: CommandId
    text?: string
    textClass?: string
    /** Only for a button that switches something. Vue would make a missing one `false`. */
    pressed?: boolean
    disabled?: boolean
  }>(),
  { pressed: undefined },
)

const info = computed<CommandInfo | null>(() => (props.command ? COMMANDS[props.command] : null))
const name = computed(() => props.label ?? info.value?.label ?? '')
</script>

<template>
  <button
    type="button"
    :disabled="disabled"
    :aria-label="name"
    :aria-pressed="pressed"
    :data-tip="name"
    :data-keys="info?.keys"
    class="inline-flex h-8 min-w-8 shrink-0 items-center justify-center gap-1.5 rounded-md px-2 text-base font-medium text-ink-2 transition-colors hover:bg-hover hover:text-ink active:bg-active disabled:pointer-events-none disabled:opacity-40 aria-expanded:bg-active aria-expanded:text-ink"
  >
    <component :is="icon" class="size-4 shrink-0" :stroke-width="1.75" aria-hidden="true" />
    <span v-if="text" class="toolbar-text" :class="textClass">{{ text }}</span>
    <slot />
  </button>
</template>
