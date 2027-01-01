<script setup lang="ts">
import { ref } from 'vue'
import licence from '../../../LICENSE?raw'
import { useBackend } from '@/lib/api'
import { useSettings } from '@/stores/settings'
import { useUi } from '@/stores/ui'
import { useUpdates } from '@/stores/updates'
import Btn from '../ui/Btn.vue'
import Logo from '../ui/Logo.vue'
import Modal from '../ui/Modal.vue'
import Switch from '../ui/Switch.vue'
import UpdateStatus from '../UpdateStatus.vue'
import Licences from './Licences.vue'
import Row from './Row.vue'
import Section from './Section.vue'

const SOURCE = 'https://github.com/mrgodhani/deskpost'

const ui = useUi()
const settings = useSettings()
const updates = useUpdates()
const open = ref<'own' | 'others' | null>(null)
const visit = () => void useBackend().openExternal(SOURCE).catch(ui.reportError)
</script>

<template>
  <div>
    <Logo :size="30" />
    <p v-if="updates.state" class="mt-3 text-ink-2">Version {{ updates.state.version }}</p>
    <!-- Above the rest, so that it is in view when a check opens this page. -->
    <Section v-if="updates.shown" title="Updates">
      <UpdateStatus />
      <div v-if="updates.canCheck" class="mt-5">
        <Row label="Check for updates automatically">
          <Switch
            label="Check for updates automatically"
            :model-value="settings.values.automaticUpdateChecks === true"
            @update:model-value="settings.update({ automaticUpdateChecks: $event })"
          />
        </Row>
      </div>
    </Section>
    <div class="mt-9 max-w-[62ch] space-y-3 text-ink-2">
      <p>
        There is no Deskpost account and no Deskpost server. Deskpost never trains on your mail.
      </p>
      <p>There is no calendar in this release.</p>
      <p>Free and open source under the MIT licence. Copyright (c) 2026 Meet Godhani.</p>
    </div>
    <div class="mt-7">
      <Row label="Deskpost’s licence">
        <Btn @click="open = 'own'">Read the licence</Btn>
      </Row>
      <Row label="Source code" note="Opens github.com in your browser.">
        <Btn @click="visit">Open the source code</Btn>
      </Row>
      <Row label="Other people’s software">
        <Btn @click="open = 'others'">Licences of other software</Btn>
      </Row>
    </div>
    <Modal v-if="open === 'own'" title="Deskpost’s licence" width="40rem" @close="open = null">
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
