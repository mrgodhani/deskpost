<script setup lang="ts">
import { SquareCheck, SquareX } from '@lucide/vue'
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, watch, type Component } from 'vue'
import { COMMANDS, type CommandId, type CommandInfo } from '@/lib/commands'
import type { MenuPoint } from '@/lib/focus'
import { plural } from '@/lib/format'
import { ICONS } from '@/lib/icons'
import { useActions, type Offer } from '@/stores/actions'
import { useCompose } from '@/stores/compose'
import { useMail } from '@/stores/mail'
import { usePanes } from '@/stores/panes'
import Menu from '../ui/Menu.vue'
import MenuItem from '../ui/MenuItem.vue'
import CategoryMenu from './CategoryMenu.vue'
import SnoozeMenu from './SnoozeMenu.vue'

/**
 * Acts on a row without opening it, or on all that are selected with it. There
 * is one for the whole list, because a row can go while its menu is open.
 */
const props = defineProps<{
  /** Gives the focus to this row, or to the one that is now at this place. */
  focus: (id: number, place: number) => void
}>()
const mail = useMail()
const actions = useActions()
const compose = useCompose()
const panes = usePanes()

interface Item {
  icon: Component
  label: string
  keys?: string
  danger?: boolean
  run: () => unknown
}
/** Fixed when the menu opens. Mail can come and go, and be selected, meanwhile. */
interface Opened {
  ids: number[]
  from: MenuPoint
  /** Said first, when it is not simply this row. */
  note: string | null
  current: string | null
  groups: Item[][]
}
const opened = shallowRef<Opened>()
const choosing = ref(false)
/** The menu for a time or a category, which an item of this one opens. */
const form = computed(() => actions.menuAt('row'))
onBeforeUnmount(() => actions.shut('row'))

const command = (id: CommandId, icon: Component, run: Item['run'], label?: string): Item => {
  const info: CommandInfo = COMMANDS[id]
  return { icon, label: label ?? info.label, keys: info.keys, run }
}
const fromOffer = ({ icon, name, keys, danger, run }: Offer): Item => ({
  icon: ICONS[icon],
  label: name,
  keys,
  danger,
  run,
})

function show(id: number, at: { x: number; y: number }) {
  actions.shut('row')
  const ticked = mail.checked.has(id)
  const several = ticked && mail.checked.size > 1
  const ids = several ? [...mail.checked] : [id]
  const place = mail.threads.findIndex((t) => ids.includes(t.id))
  const offers = actions.offers(ids, 'row')
  const answer = (kind: 'reply' | 'replyAll' | 'forward') =>
    command(kind, ICONS[kind], () => compose.answer(id, kind))
  // Where they take turns, the list keeps the place while selecting.
  const readable = !several && !(panes.reading === 'turns' && mail.checked.size)

  const groups: Item[][] = [
    readable ? [answer('reply'), answer('replyAll'), answer('forward')] : [],
    offers.filter((offer) => !offer.marks).map(fromOffer),
    offers.filter((offer) => offer.marks).map(fromOffer),
    [
      ticked
        ? { icon: SquareX, label: 'Clear selection', run: () => (mail.checked = new Set()) }
        : command('select', SquareCheck, () => mail.toggle(id), 'Select'),
    ],
  ]
  opened.value = {
    ids,
    from: { ...at, focus: () => props.focus(id, place) },
    note: several
      ? plural(ids.length, 'conversation')
      : !ticked && mail.checked.size
        ? 'This conversation only'
        : null,
    current: several ? null : (mail.threads[place]?.categoryId ?? null),
    groups: groups.filter((g) => g.length),
  }
  choosing.value = true
}

/** Closes first, so that what opens next finds the focus on the row and can give it back. */
function choose(item: Item) {
  choosing.value = false
  void nextTick(item.run)
}

/** Nothing is done to mail that cannot be seen, or once all of it has left the list. */
watch(
  () => !!mail.listError || !mail.threads.some((t) => opened.value?.ids.includes(t.id)),
  (gone) => {
    if (!gone) return
    choosing.value = false
    actions.shut('row')
  },
)

defineExpose({
  show,
  /** The conversations that a menu is open for. */
  ids: computed(() => (choosing.value || form.value ? (opened.value?.ids ?? []) : [])),
})
</script>

<template>
  <template v-if="opened">
    <Menu
      v-model:open="choosing"
      :label="opened.note ?? 'Actions for this conversation'"
      :width="248"
      :from="opened.from"
    >
      <!-- The name of the menu says the same. -->
      <p v-if="opened.note" class="px-2 pt-1 pb-1.5 text-sm text-ink-3" aria-hidden="true">
        {{ opened.note }}
      </p>
      <template v-for="(group, i) in opened.groups" :key="i">
        <div v-if="i" role="separator" class="my-1 h-px bg-line" />
        <MenuItem
          v-for="item in group"
          :key="item.label"
          :icon="item.icon"
          :keys="item.keys"
          :danger="item.danger"
          @click="choose(item)"
          >{{ item.label }}</MenuItem
        >
      </template>
    </Menu>
    <SnoozeMenu
      :open="form?.id === 'snooze'"
      :from="opened.from"
      :of="opened.ids"
      @update:open="actions.shut('row')"
    />
    <CategoryMenu
      :open="form?.id === 'categorize'"
      :from="opened.from"
      :of="opened.ids"
      :current="opened.current"
      :bulk="opened.ids.length > 1"
      @update:open="actions.shut('row')"
    />
  </template>
</template>
