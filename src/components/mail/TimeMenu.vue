<script setup lang="ts">
import { computed, defineAsyncComponent, ref, useId, watch } from 'vue'
import { addDays, dayOf, readTime, timeOn, writeTime } from '@/lib/calendar'
import type { MenuPoint } from '@/lib/focus'
import { fullDate, shortDate } from '@/lib/format'
import { choiceTime, snoozeChoices } from '@/lib/snooze'
import Btn from '../ui/Btn.vue'
import Menu from '../ui/Menu.vue'
import MenuItem from '../ui/MenuItem.vue'

/** Not needed to start the app, so it loads when a menu first opens. */
const Calendar = defineAsyncComponent(() => import('../ui/Calendar.vue'))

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
const message = useId()
const field = ref<HTMLInputElement>()

const NINE = 9 * 60
const STEP = 15
const DAY = 24 * 60
const now = ref(Date.now())
const day = ref(dayOf(now.value))
const time = ref('')
/** Whether the time is the person's own. Until then it follows the day. */
const own = ref(false)
/** Half a time is no mistake while it is being typed. */
const left = ref(false)

// Each time it opens anew, as a day chosen last week is of no use now.
watch(
  open,
  (is) => {
    if (!is) return
    now.value = Date.now()
    day.value = addDays(dayOf(now.value), 1)
    own.value = false
    left.value = false
  },
  { immediate: true },
)

/** Nine, or the next full hour on a day when that is over. */
function suggested() {
  const over = timeOn(day.value, NINE) <= now.value
  return over ? Math.min((new Date(now.value).getHours() + 1) * 60, DAY - 1) : NINE
}
watch(
  [day, open],
  () => {
    if (!own.value) time.value = writeTime(suggested())
  },
  { immediate: true },
)

const minutes = computed(() => readTime(time.value))
const at = computed(() => (minutes.value === null ? null : timeOn(day.value, minutes.value)))
const example = `Type a time, such as ${writeTime(NINE)}`
const problem = computed(() => {
  if (at.value === null) return left.value ? example : ''
  return at.value > now.value ? '' : `${shortDate(at.value)} has passed.`
})

/** To the next quarter of an hour, and around at midnight. */
function step(by: 1 | -1) {
  const from = (minutes.value ?? NINE) / STEP
  const to = (by > 0 ? Math.floor(from) + 1 : Math.ceil(from) - 1) * STEP
  time.value = writeTime((to + DAY) % DAY)
  own.value = true
}

function leave() {
  left.value = true
  if (minutes.value !== null) time.value = writeTime(minutes.value)
}

function pickCustom() {
  now.value = Date.now()
  left.value = true
  if (at.value === null || problem.value) return field.value?.focus()
  // First, as with a choice in the list: once it is closed, what it was for is forgotten.
  emit('pick', at.value)
  open.value = false
}
</script>

<template>
  <Menu v-model:open="open" :label="label" :align="align" :width="272" :wide="540" :from="from">
    <template v-if="$slots.default" #trigger="t"><slot v-bind="t" /></template>
    <MenuItem
      v-for="c in snoozeChoices()"
      :key="c.label"
      :hint="choiceTime(c.at)"
      @click="emit('pick', c.at)"
      >{{ c.label }}</MenuItem
    >
    <template #footer="{ beside }">
      <form
        aria-label="Choose a date and time"
        novalidate
        class="border-line"
        :class="beside ? '-my-1 ml-1 row-span-2 border-l py-1 pl-1' : 'mt-1 border-t pt-1'"
        @submit.prevent="pickCustom"
      >
        <!-- As high as the month, which takes a moment the first time. -->
        <div class="min-h-62">
          <Calendar v-model="day" :min="dayOf(now)" />
        </div>
        <div class="mt-1 flex items-center gap-2 border-t border-line px-2 pt-2">
          <label :for="`${message}-time`" class="flex-1 text-ink-2">Time</label>
          <input
            :id="`${message}-time`"
            ref="field"
            v-model="time"
            role="spinbutton"
            aria-valuemin="0"
            :aria-valuemax="DAY - 1"
            :aria-valuenow="minutes ?? undefined"
            :aria-valuetext="time"
            autocomplete="off"
            spellcheck="false"
            class="field tabular w-24"
            :aria-invalid="!!problem"
            :aria-describedby="message"
            @input="own = true"
            @focus="field?.select()"
            @blur="leave"
            @keydown.up.prevent="step(1)"
            @keydown.down.prevent="step(-1)"
          />
          <Btn type="submit" variant="primary" :aria-describedby="message">{{ action }}</Btn>
        </div>
        <!-- Always one line, so that the menu keeps its size. -->
        <p :id="message" class="truncate px-2 py-1.5 text-sm text-ink-3">
          <span v-if="problem" role="alert" class="text-danger">{{ problem }}</span>
          <template v-else>{{ at === null ? example : fullDate(at) }}</template>
        </p>
      </form>
      <p
        class="px-2 pt-1 pb-1.5 text-sm text-ink-3"
        :class="beside ? 'col-start-1 row-start-2 self-end' : 'border-t border-line'"
      >
        {{ note }}
      </p>
    </template>
  </Menu>
</template>
