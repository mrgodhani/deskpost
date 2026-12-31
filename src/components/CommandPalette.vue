<script setup lang="ts">
import { Search } from '@lucide/vue'
import { computed, nextTick, ref, watch } from 'vue'
import { COMMANDS, type CommandId, type CommandInfo } from '@/lib/commands'
import { useActions } from '@/stores/actions'
import { useMail } from '@/stores/mail'
import { useUi } from '@/stores/ui'
import Keys from './ui/Keys.vue'
import Modal from './ui/Modal.vue'

const emit = defineEmits<{ run: [id: CommandId] }>()
const ui = useUi()
const mail = useMail()
const actions = useActions()
const text = ref('')
const at = ref(0)
const list = ref<HTMLElement>()

interface Entry {
  id: string
  label: string
  /** The name in the list of commands, by which it is found as well: "Mark as unread". */
  other?: string
  keys?: string
  group: string
  run: () => void
}

const entries = computed<Entry[]>(() => {
  const commands = (Object.entries(COMMANDS) as [CommandId, CommandInfo][])
    .filter(([id]) => id !== 'palette' && actions.can(id))
    .map(([id, c]) => ({
      id,
      label: actions.offerOf(id)?.name ?? c.label,
      other: c.label,
      keys: c.keys,
      group: c.group as string,
      run: () => emit('run', id),
    }))
  const categories = mail.categories.map((c) => ({
    id: `cat-${c.id}`,
    label: `Show ${c.name}`,
    group: 'Categories',
    run: () => mail.go('inbox', { category: c.id }),
  }))
  const words = text.value.toLowerCase().split(/\s+/).filter(Boolean)
  const hits = ([...commands, ...categories] as Entry[]).filter((e) =>
    words.every((w) => `${e.label} ${e.other ?? ''} ${e.group}`.toLowerCase().includes(w)),
  )
  const q = text.value.trim()
  if (q)
    hits.push({
      id: 'search-mail',
      label: `Search mail for "${q}"`,
      group: 'Search',
      run: () => {
        mail.go('inbox')
        mail.filter({ search: q })
      },
    })
  return hits
})
watch(text, () => (at.value = 0))
// What it offered was for the selection. It must not go to the open conversation instead.
watch(
  () => actions.bulk,
  (now) => now || (ui.palette = false),
)
watch(at, async () => {
  await nextTick()
  list.value?.querySelector('[aria-selected=true]')?.scrollIntoView({ block: 'nearest' })
})

function choose(e?: Entry) {
  if (!e) return
  // Emit first: a closed palette can no longer emit. App runs it once focus is back.
  e.run()
  ui.palette = false
}
function keys(e: KeyboardEvent) {
  const n = entries.value.length
  if (e.key === 'ArrowDown') at.value = n ? (at.value + 1) % n : 0
  else if (e.key === 'ArrowUp') at.value = n ? (at.value - 1 + n) % n : 0
  else if (e.key === 'Enter') choose(entries.value[at.value])
  else return
  e.preventDefault()
}
</script>

<template>
  <Modal title="Command palette" hide-title width="36rem" @close="ui.palette = false">
    <div
      class="flex h-12 shrink-0 items-center gap-3 border-b border-line px-4 focus-within:border-accent-ink"
    >
      <Search class="size-4 text-ink-3" :stroke-width="1.75" aria-hidden="true" />
      <input
        v-model="text"
        class="h-full flex-1 bg-transparent text-md outline-none"
        role="combobox"
        aria-expanded="true"
        aria-controls="palette-list"
        :aria-activedescendant="entries[at] ? `cmd-${entries[at]!.id}` : undefined"
        placeholder="Type an action or search your mail"
        aria-label="Type an action or search your mail"
        autofocus
        spellcheck="false"
        @keydown="keys"
      />
    </div>
    <ul
      id="palette-list"
      ref="list"
      role="listbox"
      aria-label="Actions"
      class="max-h-88 overflow-y-auto p-1.5"
    >
      <template v-for="(e, i) in entries" :key="e.id">
        <li
          v-if="e.group !== entries[i - 1]?.group"
          role="presentation"
          class="px-2.5 pt-2.5 pb-1 text-sm text-ink-3"
        >
          {{ e.group }}
        </li>
        <li
          :id="`cmd-${e.id}`"
          role="option"
          :aria-selected="i === at"
          class="flex h-9 cursor-default items-center rounded-md px-2.5 aria-selected:bg-selected"
          @pointermove="at = i"
          @click="choose(e)"
        >
          <span class="flex-1 truncate">{{ e.label }}</span><Keys v-if="e.keys" :keys="e.keys" />
        </li>
      </template>
    </ul>
  </Modal>
</template>
