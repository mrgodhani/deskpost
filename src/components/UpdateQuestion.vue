<script setup lang="ts">
import { useSettings } from '@/stores/settings'
import { useUpdates } from '@/stores/updates'
import Btn from './ui/Btn.vue'
import Modal from './ui/Modal.vue'

const emit = defineEmits<{ close: [] }>()
const settings = useSettings()
const updates = useUpdates()

/** Closes also when the answer cannot be saved. The next start then asks again. */
function answer(automatic: boolean) {
  emit('close')
  void settings.update({ automaticUpdateChecks: automatic })
}
</script>

<!-- Both buttons look the same, so that neither answer is the suggested one. -->
<template>
  <Modal title="Check for updates automatically?" @close="answer(false)">
    <div class="space-y-2 overflow-y-auto px-5 pt-2 text-ink-2">
      <p>
        Deskpost can ask GitHub for a newer version at each start and every 6 hours.
        {{
          updates.state?.place === 'deb'
            ? 'It then shows a link to the new version.'
            : 'It then downloads the new version and installs it when you restart or quit.'
        }}
      </p>
      <p>
        GitHub sees your IP address, but nothing about your mail or accounts. You can change this in
        Settings, under About.
      </p>
    </div>
    <div class="flex flex-wrap justify-end gap-2 p-5">
      <Btn @click="answer(false)">Only when I ask</Btn
      ><Btn @click="answer(true)">Check automatically</Btn>
    </div>
  </Modal>
</template>
