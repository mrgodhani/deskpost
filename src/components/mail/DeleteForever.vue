<script setup lang="ts">
import { nextTick, watch } from 'vue'
import { plural } from '@/lib/format'
import { restoreFocus } from '@/lib/focus'
import { useMail } from '@/stores/mail'
import Btn from '../ui/Btn.vue'
import Modal from '../ui/Modal.vue'

const mail = useMail()

/** The button that asked goes with the selection, here or once the mail is deleted. */
const refocus = () => nextTick(() => restoreFocus())
watch(
  () => mail.forGood.length > 0,
  (asking) => asking || void refocus(),
  { flush: 'post' },
)

async function confirm() {
  await mail.deleteForGood()
  await refocus()
}
</script>

<template>
  <Modal
    v-if="mail.forGood.length"
    title="Delete for good?"
    :busy="mail.deletingForGood"
    @close="mail.forGood = []"
  >
    <p class="px-5 pt-2 text-ink-2" aria-live="polite">
      {{ plural(mail.forGood.length, 'conversation') }} will be removed from this computer and from
      your mail server. This cannot be undone.
    </p>
    <div class="flex justify-end gap-2 p-5">
      <Btn :disabled="mail.deletingForGood" @click="mail.forGood = []">Keep</Btn
      ><Btn variant="danger" :loading="mail.deletingForGood" @click="confirm">Delete for good</Btn>
    </div>
  </Modal>
</template>
