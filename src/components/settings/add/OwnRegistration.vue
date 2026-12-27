<script setup lang="ts">
import { computed, ref, useId } from 'vue'
import { toAppError, useBackend } from '@/lib/api'
import type { OauthProvider, OauthStatus } from '@/lib/types'
import Btn from '../../ui/Btn.vue'
import { BRAND } from './providers'

/** For people who build the app themselves. Nobody else has a client ID. */
const props = defineProps<{ provider: OauthProvider }>()
const emit = defineEmits<{ saved: [status: OauthStatus] }>()
const id = useId()
const open = ref(false)
const clientId = ref('')
const clientSecret = ref('')
const busy = ref(false)
const error = ref('')
const google = computed(() => props.provider === 'google')

async function save() {
  if (busy.value) return
  busy.value = true
  error.value = ''
  try {
    const status = await useBackend().setOauthClient(
      props.provider,
      clientId.value.trim() || null,
      clientSecret.value.trim() || null,
    )
    clientId.value = clientSecret.value = ''
    emit('saved', status)
  } catch (e) {
    error.value = toAppError(e).message
  } finally {
    busy.value = false
  }
}
</script>

<template>
  <div class="max-w-md">
    <button
      type="button"
      class="font-medium text-accent-ink hover:underline"
      :aria-expanded="open"
      @click="open = !open"
    >
      Use your own registration
    </button>
    <form v-if="open" class="mt-3" novalidate @submit.prevent="save">
      <p class="text-ink-2">
        For people who build Sortwren themselves. Register a desktop app with
        {{ BRAND[provider] }}, then paste its client ID.
      </p>
      <label :for="`${id}-client`" class="mt-4 mb-1 block font-medium"
        >{{ BRAND[provider] }} OAuth client ID</label
      >
      <input
        :id="`${id}-client`"
        v-model="clientId"
        class="field"
        spellcheck="false"
        autocomplete="off"
      />
      <template v-if="google">
        <label :for="`${id}-secret`" class="mt-4 mb-1 block font-medium"
          >Google client secret</label
        >
        <input
          :id="`${id}-secret`"
          v-model="clientSecret"
          type="password"
          class="field"
          autocomplete="off"
          :aria-describedby="`${id}-kept`"
        />
        <p :id="`${id}-kept`" class="mt-1.5 text-ink-3">
          Google issues it with the client ID. Kept in your computer's credential store.
        </p>
      </template>
      <div role="alert">
        <p v-if="error" class="mt-4 text-danger">{{ error }}</p>
      </div>
      <Btn
        type="submit"
        class="mt-4"
        :loading="busy"
        :disabled="!clientId.trim() || (google && !clientSecret.trim())"
        >Save registration</Btn
      >
    </form>
  </div>
</template>
