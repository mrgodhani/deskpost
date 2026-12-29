<script setup lang="ts">
import { computed } from 'vue'
import { useUi } from '@/stores/ui'
import Btn from '../../ui/Btn.vue'
import { commandFor, isBlock, KINDS, type AgentKind } from './command'

/** What the person runs or pastes so that an agent can reach Sortwren. It holds the agent's key. */
const props = defineProps<{ kind: AgentKind; helper: string; secret: string; agent: string }>()
const ui = useUi()
const block = computed(() => isBlock(props.kind))
const command = computed(() => commandFor(props.kind, props.helper, props.secret))
const how = computed(() => {
  if (props.kind === 'cursor')
    return 'Put this in the file .cursor/mcp.json in your home folder. If the file already lists servers, add the “sortwren” part to them.'
  if (props.kind === 'other')
    return 'Put this where your agent keeps its MCP servers. Most agents read this form. Your agent’s instructions say which file it is.'
  const name = KINDS.find(({ id }) => id === props.kind)!.name
  return `Paste this into a terminal and press Enter. It adds Sortwren to the settings of ${name}.`
})

async function copy() {
  try {
    await navigator.clipboard.writeText(command.value)
    ui.toast('Copied')
  } catch {
    ui.toast(
      `The ${block.value ? 'block' : 'command'} could not be copied. Select it and copy it instead.`,
      { tone: 'error' },
    )
  }
}
</script>

<template>
  <div>
    <p class="max-w-[68ch] text-ink-2">{{ how }}</p>
    <pre
      tabindex="0"
      role="group"
      :aria-label="`${block ? 'Settings block' : 'Command'} with the key of ${agent}`"
      class="selectable mt-2 overflow-auto rounded-md bg-sunken p-3 font-mono text-sm whitespace-pre-wrap text-ink [overflow-wrap:anywhere]"
      >{{ command }}</pre>
    <Btn class="mt-2" @click="copy">Copy</Btn>
    <p class="mt-3 max-w-[68ch] text-ink-3">
      This holds the agent’s key, and Sortwren shows it only once. The key then stays in the agent’s
      own settings{{ block ? '' : ' and in the terminal’s history' }}. Any program that runs as you
      and can read {{ block ? 'that file' : 'those' }} can use it. Copy puts it on the clipboard. It
      stops working if Sortwren is moved to another folder.
    </p>
  </div>
</template>
