<script setup lang="ts">
import {
  ArrowLeft,
  Info,
  Keyboard,
  ShieldCheck,
  SlidersHorizontal,
  Sparkles,
  Tags,
  UserRound,
} from '@lucide/vue'
import { computed, onMounted, ref, watch, type Component } from 'vue'
import { useBackend } from '@/lib/api'
import { useUi, type SettingsSection } from '@/stores/ui'
import Logo from '../ui/Logo.vue'
import Splitter from '../ui/Splitter.vue'
import Accounts from './Accounts.vue'
import AiProviders from './AiProviders.vue'
import General from './General.vue'
import Privacy from './Privacy.vue'
import Shortcuts from './Shortcuts.vue'
import Sorting from './Sorting.vue'

const ui = useUi()
const version = ref('')
const pane = ref<HTMLElement>()
const sections: { id: SettingsSection; label: string; icon: Component }[] = [
  { id: 'accounts', label: 'Accounts', icon: UserRound },
  { id: 'ai', label: 'AI providers', icon: Sparkles },
  { id: 'sorting', label: 'Sorting', icon: Tags },
  { id: 'general', label: 'General', icon: SlidersHorizontal },
  { id: 'privacy', label: 'Privacy and data', icon: ShieldCheck },
  { id: 'shortcuts', label: 'Shortcuts', icon: Keyboard },
  { id: 'about', label: 'About', icon: Info },
]
const views: Partial<Record<SettingsSection, Component>> = {
  accounts: Accounts,
  ai: AiProviders,
  sorting: Sorting,
  general: General,
  privacy: Privacy,
  shortcuts: Shortcuts,
}
const title = computed(() => sections.find((s) => s.id === ui.section)!.label)

watch(
  () => ui.section,
  () => pane.value?.scrollTo({ top: 0 }),
)
onMounted(async () => {
  try {
    version.value = (await useBackend().dataInfo()).version
  } catch (error) {
    ui.reportError(error)
  }
})
</script>

<template>
  <div class="flex min-w-0 flex-1">
    <nav
      id="sidebar"
      class="w-(--sidebar-width) shrink-0 border-r border-line bg-app px-3 pb-3"
      aria-label="Settings"
    >
      <div class="titlebar-inset pt-3 pb-2" data-tauri-drag-region>
        <button
          type="button"
          class="flex h-9 items-center gap-2 rounded-md px-2 font-medium text-ink-2 hover:bg-hover hover:text-ink"
          @click="ui.screen = 'mail'"
        >
          <ArrowLeft class="size-4" :stroke-width="1.75" aria-hidden="true" />Back to mail
        </button>
      </div>
      <ul>
        <li v-for="s in sections" :key="s.id">
          <button
            type="button"
            class="flex h-7.5 w-full items-center gap-2.5 rounded-md px-2 text-left text-ink-2 hover:bg-hover aria-[current=page]:bg-active aria-[current=page]:font-medium aria-[current=page]:text-ink"
            :aria-current="ui.section === s.id ? 'page' : undefined"
            @click="ui.section = s.id"
          >
            <component :is="s.icon" class="size-4" :stroke-width="1.75" aria-hidden="true" />{{
              s.label
            }}
          </button>
        </li>
      </ul>
    </nav>
    <Splitter pane="sidebar" label="Resize sidebar" controls="sidebar" />
    <main ref="pane" class="min-w-0 flex-1 overflow-y-auto bg-surface">
      <div class="h-10" data-tauri-drag-region />
      <div class="mx-auto max-w-3xl px-10 pb-20">
        <h1 class="mb-7 text-xl font-semibold tracking-tight">{{ title }}</h1>
        <component :is="views[ui.section]" v-if="views[ui.section]" :key="ui.section" />
        <div v-else class="max-w-[62ch] space-y-3 text-ink-2">
          <Logo :size="30" class="text-ink" />
          <p>Version {{ version }}</p>
          <p>
            Sortwren sorts, reads and answers your mail on your own computer. There is no Sortwren
            account and no Sortwren server.
          </p>
          <p>Calendar and mobile apps are not part of this release.</p>
        </div>
      </div>
    </main>
  </div>
</template>
