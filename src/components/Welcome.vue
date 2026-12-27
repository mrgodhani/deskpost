<script setup lang="ts">
import { ref } from 'vue'
import AddAccount from './settings/AddAccount.vue'
import Btn from './ui/Btn.vue'
import Logo from './ui/Logo.vue'

const emit = defineEmits<{ sample: []; done: [] }>()
const adding = ref(false)
const facts = [
  [
    'Your mail stays here',
    'It is copied from your provider to this computer. There is no Sortwren server.',
  ],
  [
    'Sorted with a reason',
    'Every conversation says why it is in its category, and you can change it.',
  ],
  [
    'AI only if you want it',
    'Off until you add your own key. You see each request before it is sent.',
  ],
]
</script>

<template>
  <main class="flex h-full flex-col overflow-y-auto bg-surface">
    <div class="h-12 shrink-0" data-tauri-drag-region />
    <div class="m-auto w-full max-w-xl px-8 pb-16">
      <AddAccount v-if="adding" @cancel="adding = false" @done="emit('done')" />
      <template v-else>
        <Logo :size="34" />
        <h1 class="mt-7 text-[1.75rem] leading-tight font-semibold tracking-tight">
          All your email, sorted on your own computer
        </h1>
        <dl class="mt-7 border-t border-line">
          <div
            v-for="[term, text] in facts"
            :key="term"
            class="grid grid-cols-[11rem_1fr] gap-4 max-sm:grid-cols-1 max-sm:gap-1 border-b border-line py-3"
          >
            <dt class="font-medium">{{ term }}</dt>
            <dd class="text-ink-2">{{ text }}</dd>
          </div>
        </dl>
        <div class="mt-7 flex flex-wrap gap-2">
          <Btn variant="primary" class="h-9! px-4!" @click="adding = true"
            >Add your first account</Btn
          >
          <Btn variant="ghost" class="h-9!" @click="emit('sample')"
            >Look around with sample mail</Btn
          >
        </div>
      </template>
    </div>
  </main>
</template>
