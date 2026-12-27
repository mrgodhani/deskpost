<script setup lang="ts">
import { Mail } from '@lucide/vue'
import type { OauthStatus, ProviderPreset } from '@/lib/types'
import { BROWSER, passwordName } from './providers'

const props = defineProps<{ presets: ProviderPreset[]; oauth: OauthStatus }>()
const emit = defineEmits<{ choose: [preset: ProviderPreset] }>()

/** What it takes to connect with this copy of the app. */
function needs({ provider, signIn }: ProviderPreset) {
  if (provider === 'custom') return 'Server settings'
  if (provider === 'proton') return 'Needs Bridge'
  const browser = BROWSER[provider]
  const password = signIn.some((way) => way.auth === 'password')
  if (browser && props.oauth[browser])
    return password ? 'Browser sign-in or app password' : 'Browser sign-in'
  if (!password) return 'Not available yet'
  return passwordName(provider).startsWith('App') ? 'App password' : 'Password'
}
</script>

<template>
  <ul class="border-t border-line">
    <li v-for="p in presets" :key="p.provider" class="border-b border-line">
      <button
        type="button"
        class="flex min-h-12 w-full items-center gap-3 px-2 py-1.5 text-left transition-colors hover:bg-hover"
        @click="emit('choose', p)"
      >
        <span
          class="grid size-7 shrink-0 place-items-center rounded-md bg-active text-sm font-semibold text-ink-2"
          aria-hidden="true"
          ><Mail v-if="p.provider === 'custom'" class="size-4" :stroke-width="1.75" /><template
            v-else
            >{{ p.name[0] }}</template
          ></span
        >
        <span class="flex flex-1 flex-wrap justify-between gap-x-3">
          <span class="font-medium">{{ p.name }}</span>
          <span class="text-ink-3">{{ needs(p) }}</span>
        </span>
      </button>
    </li>
  </ul>
</template>
