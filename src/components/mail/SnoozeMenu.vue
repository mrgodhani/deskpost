<script setup lang="ts">
import type { MenuPoint } from '@/lib/focus'
import { useMail } from '@/stores/mail'
import TimeMenu from './TimeMenu.vue'

defineProps<{
  /** What to snooze. Whoever opens the menu keeps it the same while it is open. */
  of: number[]
  /** Opens here, without a button. */
  from?: MenuPoint
}>()
const mail = useMail()
const open = defineModel<boolean>('open', { default: false })
</script>

<template>
  <TimeMenu
    v-model:open="open"
    :from="from"
    label="Snooze until"
    action="Snooze"
    note="Returns while Deskpost is open, or the next time you open it."
    @pick="mail.apply({ type: 'snooze', until: $event }, { ids: of })"
  >
    <template v-if="$slots.default" #default="t"><slot v-bind="t" /></template>
  </TimeMenu>
</template>
