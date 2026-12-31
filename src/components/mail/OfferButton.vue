<script setup lang="ts">
import { computed } from 'vue'
import type { ConversationCommand } from '@/lib/commands'
import { ICONS } from '@/lib/icons'
import { useActions, type Offer } from '@/stores/actions'
import IconBtn from '../ui/IconBtn.vue'
import CategoryMenu from './CategoryMenu.vue'
import SnoozeMenu from './SnoozeMenu.vue'

/** One action in the toolbar or in the selection bar, with its menu if it has one. */
defineOptions({ inheritAttrs: false })
const props = defineProps<{
  offer: Offer
  at: 'toolbar' | 'bar'
  /** Shows its name too, as far as `textClass` lets it. */
  text?: boolean
  textClass?: string
  /** The category to tick, where there is one conversation. */
  current?: string | null
}>()
const actions = useActions()

/** Where the name is too long to stand on a button. */
const SHORT: Partial<Record<ConversationCommand, string>> = {
  bringBack: 'Bring back',
  categorize: 'Category',
}
const look = computed(() => ({
  icon: ICONS[props.offer.icon],
  command: props.offer.id,
  label: props.offer.name,
  text: props.text ? (SHORT[props.offer.id] ?? props.offer.name) : undefined,
  textClass: props.textClass,
  pressed: props.offer.pressed,
  class: [
    props.offer.danger && 'text-danger',
    props.offer.pressed && '[&_svg]:fill-star [&_svg]:text-star',
  ],
}))
/** A key opens the menu as well, so what is open is not kept here. */
const menu = computed(() => actions.menuAt(props.at))
const open = computed({
  get: () => menu.value?.id === props.offer.id,
  set: (now) => (now ? props.offer.run() : actions.shut(props.at)),
})
</script>

<template>
  <SnoozeMenu
    v-if="offer.id === 'snooze'"
    v-slot="{ toggle, attrs }"
    v-model:open="open"
    :of="menu?.ids ?? []"
  >
    <IconBtn v-bind="{ ...look, ...attrs, ...$attrs }" @click="toggle" />
  </SnoozeMenu>
  <CategoryMenu
    v-else-if="offer.id === 'categorize'"
    v-slot="{ toggle, attrs }"
    v-model:open="open"
    :of="menu?.ids ?? []"
    :current="current ?? null"
    :bulk="at === 'bar'"
  >
    <IconBtn v-bind="{ ...look, ...attrs, ...$attrs }" @click="toggle" />
  </CategoryMenu>
  <IconBtn v-else v-bind="{ ...look, ...$attrs }" @click="offer.run()" />
</template>
