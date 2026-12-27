<script setup lang="ts">
import { CircleSlash2 } from '@lucide/vue'
import { ref } from 'vue'
import { useMail } from '@/stores/mail'
import Dot from '../ui/Dot.vue'
import Menu from '../ui/Menu.vue'
import MenuItem from '../ui/MenuItem.vue'

defineProps<{ current: string | null; bulk?: boolean }>()
const mail = useMail()
const open = defineModel<boolean>('open', { default: false })
const learn = ref(false)
const pick = (categoryId: string | null) =>
  void mail.apply({ type: 'categorize', categoryId, learn: learn.value && categoryId !== null })
</script>

<template>
  <Menu v-model:open="open" label="Category" :width="248">
    <template #trigger="t"><slot v-bind="t" /></template>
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
