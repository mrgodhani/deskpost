<script setup lang="ts">
import { CircleSlash2 } from '@lucide/vue'
import { ref, shallowRef, watch } from 'vue'
import type { MenuPoint } from '@/lib/focus'
import { useMail } from '@/stores/mail'
import Dot from '../ui/Dot.vue'
import Menu from '../ui/Menu.vue'
import MenuItem from '../ui/MenuItem.vue'

const props = defineProps<{
  current: string | null
  bulk?: boolean
  /** Who it is for. Otherwise the selected conversations, or else the open one. */
  of?: number[]
  /** Opens here, without a button. */
  from?: MenuPoint
}>()
const mail = useMail()
const open = defineModel<boolean>('open', { default: false })
const learn = ref(false)
/** What the menu was opened for. Some of it can leave the list meanwhile. */
const ids = shallowRef<number[]>([])
watch(
  open,
  (now) => {
    if (!now) return
    ids.value = props.of ?? mail.targets
    learn.value = false
  },
  { flush: 'sync', immediate: true },
)
const pick = (categoryId: string | null) =>
  void mail.apply(
    { type: 'categorize', categoryId, learn: learn.value && categoryId !== null },
    { ids: ids.value },
  )
</script>

<template>
  <Menu v-model:open="open" label="Category" :width="248" :from="from">
    <template v-if="$slots.default" #trigger="t"><slot v-bind="t" /></template>
    <MenuItem
      v-for="c in mail.categories"
      :key="c.id"
      :checked="current === c.id"
      @click="pick(c.id)"
    >
      <template #lead
        ><span class="grid size-4 place-items-center"><Dot :color="c.color" /></span
      ></template>
      {{ c.name }}
    </MenuItem>
    <MenuItem v-if="current || bulk" :icon="CircleSlash2" @click="pick(null)">No category</MenuItem>
    <template #footer>
      <div class="my-1 h-px bg-line" />
      <label
        class="flex items-start gap-2.5 rounded-md px-2 py-1.5 text-sm text-ink-2 hover:bg-hover"
      >
        <input v-model="learn" type="checkbox" class="mt-0.5 size-4" />
        Sort future mail from {{ bulk ? 'these senders' : 'this sender' }} the same way
      </label>
    </template>
  </Menu>
</template>
