<script setup lang="ts">
import { useAgents } from '@/stores/agents'
import { useUi } from '@/stores/ui'

/**
 * What agents read and changed since the person last opened the list of it. It counts up in place,
 * takes no focus and opens nothing. Opening the list is what ends it, so it has no way to
 * dismiss it. While every agent waits for the list to be opened, it says so first, also when no
 * agent read or changed anything: searches, drafts and refusals fill the list too.
 */
const agents = useAgents()
const ui = useUi()
</script>

<template>
  <div
    v-if="agents.stopped || agents.line"
    role="group"
    aria-label="What agents did"
    class="mb-1 flex flex-wrap items-center gap-x-2 rounded px-1.5 text-sm"
  >
    <span v-if="agents.stopped" class="py-0.5"
      >{{ agents.stopped }}<template v-if="agents.line">.</template></span
    >
    <span v-if="agents.line" class="tabular py-0.5">{{ agents.line }}</span>
    <button
      type="button"
      class="rounded py-0.5 font-medium text-ink underline underline-offset-2 hover:bg-hover"
      @click="ui.openSettings('agents', 'what-agents-did')"
    >
      Review
    </button>
  </div>
</template>
