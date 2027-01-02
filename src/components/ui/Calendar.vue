<script setup lang="ts">
import { ChevronLeft, ChevronRight } from '@lucide/vue'
import { computed, nextTick, ref, useId, watch } from 'vue'
import { addDays, addMonths, firstWeekday, weeksOf } from '@/lib/calendar'
import IconBtn from './IconBtn.vue'

/** One month to choose a day from. The arrows choose as they move, as in a list of options. */
const props = defineProps<{
  /** The first day there is to choose. */
  min: Date
}>()
const day = defineModel<Date>({ required: true })
const heading = useId()
const grid = ref<HTMLElement>()

const monthOf = (d: Date) => new Date(d.getFullYear(), d.getMonth())
const month = ref(monthOf(day.value))
watch(day, (now) => (month.value = monthOf(now)))

const first = firstWeekday()
const weeks = computed(() => weeksOf(month.value, first))
const atStart = computed(() => month.value <= props.min)
const today = new Date().toDateString()
const isToday = (d: Date) => d.toDateString() === today
const isDay = (d: Date) => d.getTime() === day.value.getTime()
const inMonth = (d: Date) => d.getMonth() === month.value.getMonth()
const name = (d: Date, parts: Intl.DateTimeFormatOptions) => d.toLocaleDateString([], parts)

/** The day that Tab reaches: the chosen one, or the first of another month. */
const stop = computed(() => {
  const days = weeks.value.flat()
  return (days.find(isDay) ?? days.find((d) => inMonth(d) && d >= props.min))?.getTime()
})

async function choose(d: Date) {
  day.value = d < props.min ? props.min : d
  await nextTick()
  // Also after a click: some systems do not give a clicked button the focus.
  grid.value?.querySelector<HTMLElement>('[tabindex="0"]')?.focus()
}

function keys(event: KeyboardEvent) {
  const from = new Date(Number((event.target as HTMLElement).dataset.day))
  const column = (from.getDay() - first + 7) % 7
  const months = event.shiftKey ? 12 : 1
  const to: Record<string, () => Date> = {
    ArrowLeft: () => addDays(from, -1),
    ArrowRight: () => addDays(from, 1),
    ArrowUp: () => addDays(from, -7),
    ArrowDown: () => addDays(from, 7),
    Home: () => addDays(from, -column),
    End: () => addDays(from, 6 - column),
    PageUp: () => addMonths(from, -months),
    PageDown: () => addMonths(from, months),
  }
  const move = to[event.key]
  if (!move) return
  event.preventDefault()
  const next = move()
  // Up keeps to its column, so it does not end on another weekday.
  if (event.key !== 'ArrowUp' || next >= props.min) void choose(next)
}
</script>

<template>
  <div>
    <div class="flex items-center pl-2">
      <h2 :id="heading" class="flex-1 font-semibold" aria-live="polite">
        {{ name(month, { month: 'long', year: 'numeric' }) }}
      </h2>
      <!-- Not really disabled, as it would then lose the focus at the first month. -->
      <IconBtn
        :icon="ChevronLeft"
        label="Previous month"
        :aria-disabled="atStart || undefined"
        class="hover:bg-selected!"
        :class="{ 'pointer-events-none opacity-40': atStart }"
        @click="atStart || (month = addMonths(month, -1))"
      />
      <IconBtn
        :icon="ChevronRight"
        label="Next month"
        class="hover:bg-selected!"
        @click="month = addMonths(month, 1)"
      />
    </div>
    <table
      ref="grid"
      role="grid"
      :aria-labelledby="heading"
      class="w-full table-fixed border-collapse text-center"
      @keydown="keys"
    >
      <thead>
        <tr>
          <th
            v-for="d in weeks[0]"
            :key="d.getDay()"
            scope="col"
            :abbr="name(d, { weekday: 'long' })"
            class="h-6 text-xs font-normal text-ink-3"
          >
            {{ name(d, { weekday: 'short' }) }}
          </th>
        </tr>
      </thead>
      <tbody>
        <tr v-for="week in weeks" :key="week[0]!.getTime()">
          <td
            v-for="d in week"
            :key="d.getTime()"
            role="gridcell"
            :aria-selected="isDay(d)"
            class="p-0"
          >
            <button
              type="button"
              :data-day="d.getTime()"
              :data-selected="isDay(d) || undefined"
              :tabindex="d.getTime() === stop ? 0 : -1"
              :disabled="d < min"
              :aria-label="
                name(d, { weekday: 'long', day: 'numeric', month: 'long', year: 'numeric' })
              "
              :aria-current="isToday(d) ? 'date' : undefined"
              class="tabular relative h-8 w-full rounded-md transition-colors disabled:opacity-45"
              :class="[
                isDay(d)
                  ? 'bg-accent text-on-accent'
                  : ['hover:bg-selected', inMonth(d) ? 'text-ink' : 'text-ink-3'],
                { 'font-semibold': isDay(d) || isToday(d), 'pointer-events-none': d < min },
              ]"
              @click="choose(d)"
            >
              {{ d.getDate() }}
              <!-- An edge and not a fill, as high contrast modes drop those. -->
              <span
                v-if="isToday(d)"
                class="absolute inset-x-0 bottom-1 mx-auto w-3 border-t-2 border-current"
              />
            </button>
          </td>
        </tr>
      </tbody>
    </table>
  </div>
</template>
