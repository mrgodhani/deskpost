<script setup lang="ts">
import { CircleAlert, PanelLeft } from '@lucide/vue'
import { computed } from 'vue'
import { useAgents } from '@/stores/agents'
import { useMail } from '@/stores/mail'
import { usePanes } from '@/stores/panes'
import { useUi } from '@/stores/ui'
import { useUpdates } from '@/stores/updates'
import IconBtn from '../ui/IconBtn.vue'

/** Stands in for the sidebar when it is not beside the mail, and says what waits at its foot. */
const agents = useAgents()
const mail = useMail()
const panes = usePanes()
const ui = useUi()
const updates = useUpdates()
const waiting = computed(() =>
  [
    mail.syncProblem && 'sync problem',
    updates.line?.mark,
    // Without the count, which goes up while an agent works.
    agents.stopped ? 'agents stopped' : agents.line && 'what agents did',
  ].filter(Boolean),
)
</script>

<template>
  <IconBtn
    v-if="!panes.sidebarBeside"
    :icon="PanelLeft"
    :label="['Mailboxes', ...waiting].join(', ')"
    class="relative -ml-1"
    @click="ui.drawer = true"
  >
    <!-- A shape in the colour of the icon, so that it shows without colours too. -->
    <span v-if="waiting.length" class="absolute top-0.5 right-0.5 rounded-full bg-surface">
      <CircleAlert class="size-3" :stroke-width="2.5" aria-hidden="true" />
    </span>
  </IconBtn>
</template>
