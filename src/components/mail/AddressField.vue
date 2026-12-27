<script setup lang="ts">
import { X } from '@lucide/vue'
import { computed, ref, useId, watch } from 'vue'
import { useBackend } from '@/lib/api'
import { parseAddresses, personName } from '@/lib/format'
import type { Address } from '@/lib/types'

const props = defineProps<{
  label: string
  /** What was typed but is no address yet, when the message moves to another window. */
  typed?: string
}>()
const emit = defineEmits<{ typed: [text: string] }>()
const model = defineModel<Address[]>({ required: true })
const text = ref(props.typed ?? '')
watch(text, (now) => emit('typed', now), { flush: 'sync' })
const error = ref('')
const found = ref<Address[]>([])
const at = ref(-1)
const input = ref<HTMLInputElement>()
const id = useId()
let run = 0

const options = computed(() =>
  found.value.filter(
    (a) => !model.value.some((m) => m.email.toLowerCase() === a.email.toLowerCase()),
  ),
)

/** Returns false when something typed is not an address, so sending can stop. */
function commit(): boolean {
  if (!text.value.trim()) return true
  const { valid, invalid } = parseAddresses(text.value)
  add(valid)
  text.value = invalid.join(', ')
  error.value = invalid.length ? `"${invalid[0]}" is not an email address` : ''
  return !invalid.length
}

function add(list: Address[]) {
  const known = new Set(model.value.map((a) => a.email.toLowerCase()))
  const fresh = list.filter((a) => !known.has(a.email.toLowerCase()))
  if (fresh.length) model.value = [...model.value, ...fresh]
  found.value = []
  at.value = -1
}

async function suggest() {
  error.value = ''
  const mine = ++run
  const q = text.value.trim()
  if (q.length < 2) return void (found.value = [])
  try {
    const list = await useBackend().contacts(q)
    if (mine === run) {
      found.value = list
      at.value = list.length ? 0 : -1
    }
  } catch {
    found.value = [] // Suggestions are optional; typing the address still works.
  }
}

function choose(a: Address) {
  add([a])
  text.value = ''
  input.value?.focus()
}

function keys(e: KeyboardEvent) {
  const list = options.value
  if (e.key === 'ArrowDown' && list.length) {
    e.preventDefault()
    at.value = (at.value + 1) % list.length
  } else if (e.key === 'ArrowUp' && list.length) {
    e.preventDefault()
    at.value = (at.value - 1 + list.length) % list.length
  } else if (
    e.key === 'Enter' ||
    e.key === ',' ||
    e.key === ';' ||
    (e.key === 'Tab' && text.value.trim())
  ) {
    if (e.metaKey || e.ctrlKey || !text.value.trim()) return
    e.preventDefault()
    const pick = list[at.value]
    if (pick && e.key !== ',' && e.key !== ';') choose(pick)
    else commit()
  } else if (e.key === 'Backspace' && !text.value && model.value.length)
    model.value = model.value.slice(0, -1)
  else if (e.key === 'Escape' && list.length) {
    e.stopPropagation()
    found.value = []
  }
}

function blur() {
  setTimeout(() => (found.value = []), 120)
  commit()
}

defineExpose({ commit, focus: () => input.value?.focus() })
</script>

<template>
  <div class="relative border-b border-line focus-within:border-accent-ink">
    <div class="flex min-h-10 flex-wrap items-center gap-1.5 py-1.5">
      <label :for="id" class="w-14 text-ink-3">{{ label }}</label>
      <span
        v-for="a in model"
        :key="a.email"
        class="inline-flex h-6.5 max-w-64 items-center gap-0.5 rounded-md bg-sunken pl-2 text-sm"
        :title="a.email"
      >
        <span class="truncate">{{ personName(a) }}</span>
        <button
          type="button"
          class="grid size-6 place-items-center rounded text-ink-3 hover:text-ink"
          :aria-label="`Remove ${a.email}`"
          @click="model = model.filter((x) => x !== a)"
        >
          <X class="size-3" aria-hidden="true" />
        </button>
      </span>
      <input
        :id="id"
        ref="input"
        v-model="text"
        class="h-7 min-w-36 flex-1 bg-transparent outline-none"
        role="combobox"
        autocomplete="off"
        spellcheck="false"
        :aria-expanded="options.length > 0"
        :aria-controls="`${id}-list`"
        :aria-activedescendant="at >= 0 ? `${id}-${at}` : undefined"
        :aria-invalid="!!error"
        :aria-describedby="error ? `${id}-error` : undefined"
        @input="suggest"
        @keydown="keys"
        @blur="blur"
      />
      <slot />
    </div>
    <p v-if="error" :id="`${id}-error`" class="pb-2 pl-15.5 text-sm text-danger" role="alert">
      {{ error }}
    </p>
    <ul
      v-if="options.length"
      :id="`${id}-list`"
      role="listbox"
      :aria-label="`${label} suggestions`"
      class="absolute top-full left-14 z-20 mt-1 w-80 rounded-lg border border-line bg-raised p-1 shadow-pop"
    >
      <li
        v-for="(a, i) in options"
        :id="`${id}-${i}`"
        :key="a.email"
        role="option"
        :aria-selected="i === at"
        class="flex cursor-default gap-2 rounded-md px-2 py-1.5 aria-selected:bg-selected"
        @pointerdown.prevent="choose(a)"
        @pointerenter="at = i"
      >
        <span class="truncate font-medium">{{ personName(a) }}</span><span
          v-if="a.name"
          class="truncate text-ink-3"
          >{{ a.email }}</span
        >
      </li>
    </ul>
  </div>
</template>
