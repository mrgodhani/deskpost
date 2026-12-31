<script setup lang="ts">
import { ref } from 'vue'
import type { MenuPoint } from '@/lib/focus'
import { choiceTime, localInput, snoozeChoices } from '@/lib/snooze'
import Btn from '../ui/Btn.vue'
import Menu from '../ui/Menu.vue'
import MenuItem from '../ui/MenuItem.vue'

/** Pick a time: used to snooze a conversation and to schedule a message. */
defineProps<{
  label: string
  note: string
  action: string
  align?: 'start' | 'end'
  /** Opens here, without a button. */
  from?: MenuPoint
}>()
const emit = defineEmits<{ pick: [at: number] }>()
const open = defineModel<boolean>('open', { default: false })
const custom = ref('')

function pickCustom() {
  const at = new Date(custom.value).getTime()
  if (!(at > Date.now())) return
  // First, as with a choice in the list: once it is closed, what it was for is forgotten.
  emit('pick', at)
  open.value = false
}
</script>

<template>
  <Menu v-model:open="open" :label="label" :align="align" :width="272" :from="from">
    <template v-if="$slots.default" #trigger="t"><slot v-bind="t" /></template>
    <MenuItem
      v-for="c in snoozeChoices()"
      :key="c.label"
      :hint="choiceTime(c.at)"
      @click="emit('pick', c.at)"
      >{{ c.label }}</MenuItem
    >
    <template #footer>
      <div class="my-1 h-px bg-line" />
      <form class="flex gap-1.5 px-2 py-1" @submit.prevent="pickCustom">
        <input
          v-model="custom"
          type="datetime-local"
          class="field min-w-0 flex-1 px-1.5"
          :min="localInput(Date.now())"
          aria-label="Choose a date and time"
          required
        />
        <Btn type="submit">{{ action }}</Btn>
      </form>
      <p class="px-2 pt-1 pb-1.5 text-sm text-ink-3">{{ note }}</p>
    </template>
  </Menu>
</template>
