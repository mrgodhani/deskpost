<script setup lang="ts">
import { ExternalLink } from '@lucide/vue'
import { useBackend } from '@/lib/api'
import type { ProviderPreset } from '@/lib/types'
import { useUi } from '@/stores/ui'
import Btn from '../../ui/Btn.vue'

defineProps<{ preset: ProviderPreset }>()
const ui = useUi()
const openPage = (url: string) => useBackend().openExternal(url).catch(ui.reportError)
</script>

<template>
  <p class="max-w-[62ch] text-ink-2">
    {{ preset.instructions }}
    <button
      v-if="preset.helpUrl"
      type="button"
      class="link inline-flex items-center gap-1"
      @click="openPage(preset.helpUrl)"
    >
      Show me how<ExternalLink class="size-3.5" aria-hidden="true" />
    </button>
  </p>
  <Btn v-if="preset.passwordPage" class="mt-3" @click="openPage(preset.passwordPage.url)"
    >Open {{ preset.passwordPage.name }}<ExternalLink aria-hidden="true"
  /></Btn>
</template>
