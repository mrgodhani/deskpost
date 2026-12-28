<script setup lang="ts">
import { onMounted, ref } from 'vue'
import licence from '../../../LICENSE?raw'
import { useBackend } from '@/lib/api'
import type { UpdatePlace } from '@/lib/types'
import { useUi } from '@/stores/ui'
import Btn from '../ui/Btn.vue'
import Logo from '../ui/Logo.vue'
import Modal from '../ui/Modal.vue'
import Licences from './Licences.vue'
import Row from './Row.vue'

const SOURCE = 'https://github.com/mrgodhani/sortwren'
const STORES: Partial<Record<UpdatePlace, string>> = {
  microsoftStore: 'Microsoft Store',
  snapStore: 'Snap Store',
}

const ui = useUi()
const version = ref('')
const store = ref<string>()
const open = ref<'own' | 'others' | null>(null)
const visit = () => void useBackend().openExternal(SOURCE).catch(ui.reportError)

onMounted(async () => {
  try {
    const state = await useBackend().updateState()
    version.value = state.version
    store.value = STORES[state.place]
  } catch (error) {
    ui.reportError(error)
  }
})
</script>

<template>
  <div>
    <div class="max-w-[62ch] space-y-3 text-ink-2">
      <Logo :size="30" class="text-ink" />
      <p>Version {{ version }}</p>
      <p v-if="store">The {{ store }} keeps Sortwren up to date.</p>
      <p>
        Sortwren sorts, reads and answers your mail on your own computer. There is no Sortwren
        account and no Sortwren server.
      </p>
      <p>Calendar and mobile apps are not part of this release.</p>
      <p>
        Sortwren is free and open-source software under the MIT licence. Copyright (c) 2026 Meet
        Godhani.
      </p>
    </div>
    <div class="mt-7">
      <Row label="Sortwren’s licence" note="What you may do with Sortwren, in full.">
        <Btn @click="open = 'own'">Read the licence</Btn>
      </Row>
      <Row label="Source code" note="Opens github.com in your browser.">
        <Btn @click="visit">Open the source code</Btn>
      </Row>
      <Row label="Other people’s software" note="What Sortwren is built from, with its licences.">
        <Btn @click="open = 'others'">Licences of other software</Btn>
      </Row>
    </div>
    <Modal v-if="open === 'own'" title="Sortwren’s licence" width="40rem" @close="open = null">
      <div
        role="region"
        aria-label="Text of the licence"
        tabindex="0"
        autofocus
        class="mt-3 min-h-0 overflow-y-auto border-t border-line px-5 py-4 -outline-offset-2"
      >
        <p class="wrap-anywhere whitespace-pre-wrap text-ink-2">{{ licence }}</p>
      </div>
    </Modal>
    <Licences v-if="open === 'others'" @close="open = null" />
  </div>
</template>
