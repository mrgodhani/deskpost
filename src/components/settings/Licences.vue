<script setup lang="ts">
import { ArrowLeft, Search } from '@lucide/vue'
import { computed, nextTick, onMounted, ref, shallowRef } from 'vue'
import type { LicenceEntry, LicenceList } from '@/lib/types'
import Btn from '../ui/Btn.vue'
import Modal from '../ui/Modal.vue'

const emit = defineEmits<{ close: [] }>()

const state = ref<'loading' | 'ready' | 'none' | 'failed'>('loading')
const list = shallowRef<LicenceList>({ entries: [], texts: [] })
const search = ref('')
const open = shallowRef<LicenceEntry | null>(null)
const page = ref<HTMLElement>()
const field = ref<HTMLInputElement>()
let opener: HTMLElement | null = null

const found = computed(() => {
  const wanted = search.value.trim().toLowerCase()
  return list.value.entries.filter((e) => e.name.toLowerCase().includes(wanted))
})
const summary = computed(() => {
  const all = list.value.entries.length
  if (!search.value.trim()) return `${all} parts. Not every part is in every version of Deskpost.`
  return found.value.length ? `${found.value.length} of ${all} parts` : 'No part has this name.'
})

onMounted(async () => {
  try {
    // Long, so it is loaded only here.
    const made = (await import('virtual:licences')).default
    if (made) list.value = made
    state.value = made ? 'ready' : 'none'
    // The dialog was open before this, and its focus went to Close.
    await nextTick()
    field.value?.focus()
  } catch {
    state.value = 'failed'
  }
})

async function show(entry: LicenceEntry, event: MouseEvent) {
  opener = event.currentTarget as HTMLElement
  open.value = entry
  await nextTick()
  page.value?.focus()
}
async function back() {
  open.value = null
  await nextTick()
  opener?.focus()
}
</script>

<template>
  <Modal title="Licences of other software" width="40rem" @close="emit('close')">
    <div v-if="state !== 'ready'" class="px-5 pt-3 pb-6" role="status">
      <p v-if="state === 'loading'" class="text-ink-3">Loading the list</p>
      <template v-else-if="state === 'none'">
        <p class="font-medium">There is no list in this version</p>
        <p class="mt-1 text-ink-3">
          This is a development build. The list is made for each release, or with pnpm notices.
        </p>
      </template>
      <template v-else>
        <p class="font-medium">The list could not be loaded</p>
        <p class="mt-1 text-ink-3">Restart Deskpost, then try again.</p>
      </template>
    </div>
    <template v-else>
      <!-- Kept while an entry is open, so that the place in the list is not lost. -->
      <div v-show="!open" class="flex h-[70vh] min-h-0 flex-col">
        <div class="shrink-0 px-5 pt-3 pb-3">
          <div class="relative">
            <Search
              class="pointer-events-none absolute top-2 left-2.5 size-4 text-ink-3"
              :stroke-width="1.75"
              aria-hidden="true"
            />
            <input
              ref="field"
              v-model="search"
              class="field pl-8.5"
              aria-label="Search by name"
              placeholder="Search by name"
              spellcheck="false"
            />
          </div>
          <p class="mt-2 text-sm text-ink-3" role="status">{{ summary }}</p>
        </div>
        <ul class="min-h-0 flex-1 overflow-y-auto border-t border-line pb-2">
          <li v-for="e in found" :key="list.entries.indexOf(e)" class="border-b border-line">
            <button
              type="button"
              class="flex w-full items-baseline gap-4 px-5 py-2 text-left -outline-offset-2 hover:bg-hover"
              @click="show(e, $event)"
            >
              <span class="min-w-0 flex-1 wrap-anywhere"
                ><span class="font-medium">{{ e.name }}</span>
                <span class="text-ink-3">{{ ' ' }}{{ e.version }}</span></span
              >
              {{ ' '
              }}<span class="max-w-1/2 shrink-0 text-right text-sm text-ink-3">{{
                e.licence
              }}</span>
            </button>
          </li>
        </ul>
      </div>
      <div v-if="open" class="flex h-[70vh] min-h-0 flex-col">
        <div class="shrink-0 px-3 pt-2 pb-2">
          <Btn variant="ghost" @click="back"><ArrowLeft aria-hidden="true" />Back to the list</Btn>
        </div>
        <div
          ref="page"
          role="region"
          :aria-label="`${open.name} ${open.version}`"
          tabindex="0"
          class="min-h-0 flex-1 overflow-y-auto border-t border-line px-5 py-4 -outline-offset-2"
        >
          <h3 class="text-md font-semibold wrap-anywhere">{{ open.name }} {{ open.version }}</h3>
          <dl class="mt-2 grid grid-cols-[auto_1fr] gap-x-6 gap-y-1">
            <dt class="text-ink-3">Licence</dt>
            <dd class="wrap-anywhere">
              {{ open.licence }}
              <span v-if="open.offered" class="text-ink-3">(chosen from {{ open.offered }})</span>
            </dd>
            <dt class="text-ink-3">In Deskpost for</dt>
            <dd>{{ open.systems.join(', ') }}</dd>
            <dt class="text-ink-3">Source</dt>
            <dd class="wrap-anywhere">{{ open.source }}</dd>
          </dl>
          <p v-for="note in open.notes" :key="note" class="mt-3 text-ink-2 wrap-anywhere">
            {{ note }}
          </p>
          <p
            v-for="text in open.texts"
            :key="text"
            class="mt-5 border-t border-line pt-4 wrap-anywhere whitespace-pre-wrap text-ink-2"
          >
            {{ list.texts[text] }}
          </p>
          <template v-if="open.statements.length">
            <h4 class="mt-5 border-t border-line pt-4 font-medium">
              Copyright lines in its source files
            </h4>
            <ul class="mt-2 space-y-1 text-ink-2">
              <li v-for="line in open.statements" :key="line" class="wrap-anywhere">{{ line }}</li>
            </ul>
          </template>
        </div>
      </div>
    </template>
  </Modal>
</template>
