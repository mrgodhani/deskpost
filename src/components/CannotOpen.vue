<script setup lang="ts">
import { computed, onMounted, ref, useId } from 'vue'
import { useBackend } from '@/lib/api'
import type { AppError } from '@/lib/types'
import { useUi } from '@/stores/ui'
import { useUpdates } from '@/stores/updates'
import Btn from './ui/Btn.vue'
import Modal from './ui/Modal.vue'
import UpdateStatus from './UpdateStatus.vue'

const props = defineProps<{ error: AppError }>()
const emit = defineEmits<{ retry: []; startOver: [] }>()

const titles: Record<string, string> = {
  database_locked: 'Deskpost could not unlock your mail',
  database_key_missing: 'The key to your mail is missing',
  database_corrupt: 'Your mail file is damaged',
}
const title = computed(() => titles[props.error.code] ?? 'Deskpost could not open your mail')
const damaged = computed(() => props.error.code === 'database_corrupt')
/** Only then is an empty mailbox better than trying again. */
const lost = computed(() => damaged.value || props.error.code === 'database_key_missing')
/** Only a newer version of Deskpost can open it. */
const newer = computed(() => props.error.code === 'database_newer')
const updates = useUpdates()
const asking = ref(false)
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
        <Btn :variant="newer ? 'secondary' : 'primary'" @click="emit('retry')">Try again</Btn>
        <Btn v-if="lost" @click="asking = true">Start over</Btn>
      </div>
      <div v-if="updates.shown" class="mt-7 border-t border-line pt-5">
        <UpdateStatus :quiet="!newer" />
      </div>
    </div>
    <Modal v-if="asking" title="Start with an empty mailbox?" @close="asking = false">
      <div class="space-y-2 px-5 pt-2 text-ink-2">
        <p>
          Deskpost sets the file aside and makes a new one. You add your accounts again, and mail
          that is still at your providers is downloaded again.
        </p>
        <p>
          Not coming back: drafts, messages waiting to be sent, categories you chose, rules,
          settings and the AI log.
        </p>
      </div>
      <div class="flex justify-end gap-2 p-5">
        <Btn @click="asking = false">Go back</Btn
        ><Btn variant="danger" @click="emit('startOver')">Start over</Btn>
      </div>
    </Modal>
  </main>
</template>
