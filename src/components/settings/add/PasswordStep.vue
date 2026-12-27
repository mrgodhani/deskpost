<script setup lang="ts">
import { CircleAlert, CircleCheck } from '@lucide/vue'
import { computed, nextTick, onBeforeUnmount, ref, shallowRef, useId } from 'vue'
import { toAppError, useBackend } from '@/lib/api'
import { addressIn } from '@/lib/format'
import type {
  AccountInput,
  CheckResult,
  ConnectionReport,
  ProviderPreset,
  ServerConfig,
} from '@/lib/types'
import Btn from '../../ui/Btn.vue'
import EmailField from './EmailField.vue'
import Instructions from './Instructions.vue'
import NameField from './NameField.vue'
import { passwordName } from './providers'
import ServerFields from './ServerFields.vue'
import Step from './Step.vue'

const props = defineProps<{
  preset: ProviderPreset
  /** The address is known, so it is not asked for here. */
  settled: boolean
  finish: (email: string) => void
}>()
const email = defineModel<string>('email', { required: true })
const name = defineModel<string>('name', { required: true })
const id = useId()

const { provider } = props.preset
const custom = provider === 'custom'
const server = (port: number): ServerConfig => ({ host: '', port, tls: 'implicit' })
/** What was last suggested, to tell it from what was changed by hand. */
const suggested = shallowRef(props.preset)
const servers = ref({
  imap: { ...(props.preset.imap ?? server(993)) },
  smtp: { ...(props.preset.smtp ?? server(465)) },
})
const username = ref('')
const password = ref('')
/** Bridge shows its own username and ports, so there they are open from the start. */
const advanced = ref(provider === 'proton')
const busy = ref(false)
const report = ref<ConnectionReport | null>(null)
const error = ref('')
const emailField = ref<InstanceType<typeof EmailField>>()
const passwordField = ref<HTMLInputElement>()
const complete = computed(
  () => !!password.value && !!servers.value.imap.host && !!servers.value.smtp.host,
)
/** Both servers often say the same, and once is enough. */
const results = computed((): [string, CheckResult][] => {
  if (!report.value) return []
  const { imap, smtp } = report.value
  if (!imap.ok && !smtp.ok && imap.message === smtp.message)
    return [['Incoming and outgoing mail', imap]]
  return [
    ['Incoming mail', imap],
    ['Outgoing mail', smtp],
  ]
})
let gone = false
onBeforeUnmount(() => {
  gone = true
  password.value = ''
})

/**
 * Some providers have several servers, and only the address tells which. False for an address that
 * cannot be connected, and its field then says why.
 */
async function useServersOf(address: string) {
  let next: ProviderPreset
  try {
    next = await useBackend().accountPresetFor(address, provider)
  } catch (e) {
    emailField.value?.refuse(address, toAppError(e).message)
    return false
  }
  if (addressIn(email.value) !== address) return true
  for (const kind of ['imap', 'smtp'] as const) {
    const before = suggested.value[kind]
    const now = servers.value[kind]
    const untouched =
      before?.host === now.host && before.port === now.port && before.tls === now.tls
    if (untouched && next[kind]) servers.value[kind] = { ...next[kind] }
  }
  suggested.value = next
  return true
}
const showServers = () => {
  const address = addressIn(email.value)
  if (address) void useServersOf(address)
}

/** Google shows it in groups of four letters, and the spaces are not part of it. */
function secret() {
  const bare = password.value.replace(/\s/g, '')
  return provider === 'gmail' && bare.length === 16 ? bare : password.value
}

async function connect() {
  if (busy.value) return
  const address = props.settled ? email.value : emailField.value?.check()
  if (!address || !complete.value) return
  busy.value = true
  report.value = null
  error.value = ''
  try {
    if (!props.settled && !(await useServersOf(address))) {
      busy.value = false
      return emailField.value?.focus()
    }
    const input: AccountInput = {
      provider,
      email: address,
      displayName: name.value.trim() || address.split('@')[0]!,
      username: username.value.trim() || address,
      password: secret(),
      ...servers.value,
    }
    const result = await useBackend().testAccount(input)
    if (gone) return
    report.value = result
    if (result.imap.ok && result.smtp.ok) {
      const account = await useBackend().addAccount(input)
      // Still busy, as this page goes now.
      return props.finish(account.email)
    }
  } catch (e) {
    error.value = toAppError(e).message
  }
  busy.value = false
  await nextTick()
  passwordField.value?.focus()
}
</script>

<template>
  <form class="max-w-lg" novalidate @submit.prevent="connect">
    <ol class="space-y-5">
      <Step :n="1">
        <Instructions :preset="preset" />
        <ServerFields
          v-if="custom"
          v-model:username="username"
          v-model:servers="servers"
          class="mt-4"
        />
      </Step>
      <Step :n="2">
        <EmailField
          v-if="!settled"
          ref="emailField"
          v-model="email"
          class="mb-4"
          @focusout="showServers"
        />
        <label :for="`${id}-password`" class="mb-1 block font-medium">{{
          passwordName(provider)
        }}</label>
        <input
          :id="`${id}-password`"
          ref="passwordField"
          v-model="password"
          type="password"
          class="field"
          autocomplete="off"
          :data-start="custom ? undefined : ''"
          :aria-describedby="`${id}-kept`"
        />
        <p :id="`${id}-kept`" class="mt-1.5 text-ink-3">
          Kept in your computer's credential store, not in Sortwren's files.
        </p>
        <!-- There from the start, because a region that arrives already filled is often not read out. -->
        <div role="alert">
          <ul v-if="report" class="mt-3 space-y-2">
            <li v-for="[kind, r] in results" :key="kind" class="flex gap-2">
              <component
                :is="r.ok ? CircleCheck : CircleAlert"
                class="mt-0.5 size-4 shrink-0"
                :class="r.ok ? 'text-ok' : 'text-danger'"
                aria-hidden="true"
              />
              <span class="min-w-0 wrap-anywhere"
                ><span class="font-medium">{{ kind }}:</span> {{ r.message }}</span
              >
            </li>
          </ul>
          <p v-if="error" class="mt-3 text-danger">{{ error }}</p>
        </div>
        <NameField v-model="name" class="mt-4" />

        <template v-if="!custom">
          <button
            type="button"
            class="mt-4 block font-medium text-accent-ink hover:underline"
            :aria-expanded="advanced"
            @click="advanced = !advanced"
          >
            {{ advanced ? 'Hide server settings' : 'Server settings' }}
          </button>
          <ServerFields
            v-if="advanced"
            v-model:username="username"
            v-model:servers="servers"
            class="mt-4"
          />
        </template>

        <Btn type="submit" variant="primary" class="mt-5" :loading="busy" :disabled="!complete">{{
          busy ? 'Checking the connection' : 'Connect'
        }}</Btn>
      </Step>
    </ol>
  </form>
</template>
