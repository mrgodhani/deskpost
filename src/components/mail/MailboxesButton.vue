<script setup lang="ts">
import { PanelLeft } from '@lucide/vue'
import { usePanes } from '@/stores/panes'
import { useUi } from '@/stores/ui'
import IconBtn from '../ui/IconBtn.vue'

/** Stands in for the sidebar when it is not beside the mail. */
const panes = usePanes()
const ui = useUi()
</script>

<template>
  <IconBtn
    v-if="!panes.sidebarBeside"
    :icon="PanelLeft"
    label="Mailboxes"
    class="-ml-1"
    @click="ui.drawer = true"
  />
</template>
