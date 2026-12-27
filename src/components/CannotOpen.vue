<script setup lang="ts">
import { computed, onMounted, ref, useId } from 'vue'
import { useBackend } from '@/lib/api'
import type { AppError } from '@/lib/types'
import { useUi } from '@/stores/ui'
import Btn from './ui/Btn.vue'

const props = defineProps<{ error: AppError }>()
const emit = defineEmits<{ retry: [] }>()

const titles: Record<string, string> = {
  database_locked: 'Sortwren could not unlock your mail',
  database_key_missing: 'The key to your mail is missing',
  database_corrupt: 'Your mail file is damaged',
}
const title = computed(() => titles[props.error.code] ?? 'Sortwren could not open your mail')
const damaged = computed(() => props.error.code === 'database_corrupt')
const path = ref('')
const screen = ref<HTMLElement>()
const id = useId()

onMounted(async () => {
  // Read out from here, and the next Tab is on the first button.
  screen.value?.focus()
  if (!damaged.value) return
  try {
    path.value = (await useBackend().dataInfo()).path
  } catch (error) {
    useUi().reportError(error)
  }
})
</script>

<template>
  <main
    ref="screen"
    tabindex="-1"
    :aria-labelledby="`${id}-title`"
    :aria-describedby="`${id}-text`"
    class="flex h-full flex-col overflow-y-auto bg-surface outline-none"
  >
    <div class="h-12 shrink-0" data-tauri-drag-region />
    <div class="m-auto w-full max-w-lg px-8 pb-12">
      <h1 :id="`${id}-title`" class="text-lg font-semibold">{{ title }}</h1>
      <div :id="`${id}-text`" class="mt-2 space-y-2 text-ink-2">
        <p class="selectable">{{ error.message }}</p>
        <p v-if="path" class="selectable rounded-md bg-sunken p-2.5 text-sm break-all">
          {{ path }}
        </p>
        <p>Mail at your provider is not affected.</p>
      </div>
      <div class="mt-5 flex gap-2">
        <Btn variant="primary" @click="emit('retry')">Try again</Btn>
      </div>
    </div>
  </main>
</template>
