<script setup lang="ts">
import AddAccount from './settings/AddAccount.vue'
import Logo from './ui/Logo.vue'

const emit = defineEmits<{ done: [] }>()
const facts = [
  [
    'Sorted with a reason',
    'Every conversation says why it is in its category, and you can change it.',
  ],
  [
    'Kept on your computer',
    'Your mail is copied from your provider to this computer. There is no Deskpost server.',
  ],
  [
    'AI only if you want it',
    'Off until you turn it on. You see each request before it is sent, unless you turn on automatic sorting. An agent you add reads mail without a preview, in the accounts you choose.',
  ],
]
</script>

<template>
  <main class="flex h-full flex-col overflow-y-auto bg-surface">
    <div class="h-12 shrink-0" data-tauri-drag-region />
    <!-- In the middle of a tall window, and at the same height for every step. -->
    <div class="mx-auto w-full max-w-xl px-8 pt-[max(0px,calc(50vh-22rem))] pb-16">
      <AddAccount first @done="emit('done')">
        <template #before="{ titleId }">
          <Logo :size="32" />
          <h1 :id="titleId" class="mt-7 text-[1.75rem] leading-tight font-semibold tracking-tight">
            Your email in one app, on your own computer
          </h1>
          <p class="mt-3 text-ink-2">Start with one address. You can add more later.</p>
        </template>
        <template #after>
          <dl class="mt-9 border-t border-line">
            <div
              v-for="[term, text] in facts"
              :key="term"
              class="grid grid-cols-[11rem_1fr] gap-4 max-sm:grid-cols-1 max-sm:gap-1 border-b border-line py-3"
            >
              <dt class="font-medium">{{ term }}</dt>
              <dd class="text-ink-2">{{ text }}</dd>
            </div>
          </dl>
        </template>
      </AddAccount>
    </div>
  </main>
</template>
