<script setup lang="ts">
import { Check } from '@lucide/vue'
import type { Component } from 'vue'
import Keys from './Keys.vue'

withDefaults(
  defineProps<{
    icon?: Component
    keys?: string
    /** Only for something to choose. Vue would make a missing one `false`. */
    checked?: boolean
    /** On or off by itself, and not one of several choices. */
    toggles?: boolean
    danger?: boolean
    hint?: string
    disabled?: boolean
  }>(),
  { checked: undefined },
)
</script>

<template>
  <button
    type="button"
    :role="checked === undefined ? 'menuitem' : toggles ? 'menuitemcheckbox' : 'menuitemradio'"
    :aria-checked="checked"
    :disabled="disabled"
    class="flex min-h-8 w-full items-center gap-2.5 rounded-md px-2 py-1 text-left text-base hover:bg-selected focus:bg-selected focus-visible:-outline-offset-2 disabled:opacity-45"
    :class="danger ? 'text-danger' : 'text-ink'"
  >
    <component
      :is="icon"
      v-if="icon"
      class="size-4 shrink-0"
      :class="danger ? '' : 'text-ink-3'"
      :stroke-width="1.75"
      aria-hidden="true"
    />
    <slot name="lead" />
    <!-- With wider letters the hint takes a second line, as the name says what is chosen. -->
    <span :class="hint ? 'shrink-0 grow' : 'min-w-0 flex-1 truncate'"><slot /></span>
    <span v-if="hint" class="min-w-0 text-right text-sm text-ink-3">{{ hint }}</span>
    <Keys v-if="keys" :keys="keys" />
    <Check v-if="checked" class="size-4 shrink-0 text-accent-ink" aria-hidden="true" />
  </button>
</template>
