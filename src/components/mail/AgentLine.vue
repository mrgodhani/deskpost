<script setup lang="ts">
import { useAgents } from '@/stores/agents'
import { useUi } from '@/stores/ui'

/**
 * What agents read and changed since the person last opened the list of it. It counts up in place,
 * takes no focus and opens nothing. Looking at the list is what ends it, so it has no way to
 * dismiss it.
 */
const agents = useAgents()
const ui = useUi()
</script>

<template>
  <div
    v-if="agents.line"
    role="group"
    aria-label="What agents did"
    class="mb-1 flex flex-wrap items-center gap-x-2 rounded px-1.5 text-sm"
  >
    <span class="tabular py-0.5">{{ agents.line }}</span>
    <button
      type="button"
      class="rounded py-0.5 font-medium text-ink underline underline-offset-2 hover:bg-hover"
      @click="ui.openSettings('agents', 'what-agents-did')"
    >
      Review
    </button>
  </div>
</template>
