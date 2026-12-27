<script setup lang="ts">
import { nextTick, onBeforeUnmount, ref } from 'vue'
import { toAppError, useBackend } from '@/lib/api'
import type { OauthProvider, SignInMethod } from '@/lib/types'
import { useUi } from '@/stores/ui'
import BrandButton from '../../ui/BrandButton.vue'
import Btn from '../../ui/Btn.vue'
import EmailField from './EmailField.vue'
import Instructions from './Instructions.vue'
import NameField from './NameField.vue'
import { BRAND } from './providers'
import Step from './Step.vue'

const props = defineProps<{
  provider: OauthProvider
  way: SignInMethod
  /** The address is known, so it is not asked for here. */
  settled: boolean
  finish: (email: string) => void
}>()
const email = defineModel<string>('email', { required: true })
const name = defineModel<string>('name', { required: true })
const ui = useUi()

/** Microsoft wants something done first. Google only wants to be signed in to. */
const first = props.provider === 'microsoft'
const waiting = ref(false)
const error = ref('')
const form = ref<HTMLFormElement>()
const emailField = ref<InstanceType<typeof EmailField>>()
const cancel = () => useBackend().cancelOauth().catch(ui.reportError)
const focus = async (what: string) => {
  await nextTick()
  form.value?.querySelector<HTMLElement>(what)?.focus()
}
onBeforeUnmount(() => {
  if (waiting.value) void cancel()
})

async function signIn() {
  if (waiting.value) return
  const address = props.settled ? email.value : emailField.value?.check()
  if (!address) return
  waiting.value = true
  error.value = ''
  void focus('[data-cancel]')
  try {
    const account = await useBackend().addOauthAccount(
      props.provider,
      address,
      name.value.trim() || address.split('@')[0]!,
    )
    waiting.value = false
    return props.finish(account.email)
  } catch (e) {
    const failure = toAppError(e)
    if (failure.code !== 'oauth_cancelled') error.value = failure.message
  }
  waiting.value = false
  void focus('[data-start]')
}
</script>

<template>
  <form ref="form" class="max-w-lg" novalidate @submit.prevent="signIn">
    <component :is="first ? 'ol' : 'div'" class="space-y-5">
      <Step :n="first ? 1 : undefined"><Instructions :way="way" /></Step>
      <Step :n="first ? 2 : undefined">
        <EmailField v-if="!settled" ref="emailField" v-model="email" class="mb-4" />
        <NameField v-model="name" />
        <div class="mt-5 flex flex-wrap items-center gap-2">
          <template v-if="waiting">
            <Btn loading>Waiting for your browser</Btn>
            <Btn variant="ghost" data-cancel @click="cancel">Cancel</Btn>
          </template>
          <BrandButton v-else type="submit" :brand="provider" data-start />
        </div>
        <p class="mt-3 text-ink-3">
          You sign in on {{ BRAND[provider] }}'s own page. Sortwren never sees your password.
        </p>
        <div role="alert">
          <p v-if="error" class="mt-4 text-danger">{{ error }}</p>
        </div>
      </Step>
    </component>
  </form>
</template>
