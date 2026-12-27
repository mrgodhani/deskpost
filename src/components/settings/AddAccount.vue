<script setup lang="ts">
import { ArrowLeft } from '@lucide/vue'
import { computed, nextTick, onBeforeUnmount, onMounted, ref, shallowRef, useId, watch } from 'vue'
import { toAppError, useBackend } from '@/lib/api'
import { addressIn } from '@/lib/format'
import type { AuthKind, OauthStatus, ProviderPreset } from '@/lib/types'
import { useMail } from '@/stores/mail'
import { useUi } from '@/stores/ui'
import Btn from '../ui/Btn.vue'
import AddressStep from './add/AddressStep.vue'
import BrowserStep from './add/BrowserStep.vue'
import OwnRegistration from './add/OwnRegistration.vue'
import PasswordStep from './add/PasswordStep.vue'
import { BROWSER } from './add/providers'
import ProviderStep from './add/ProviderStep.vue'

/** `first`: on first run, where there is nothing to go back to. */
const props = defineProps<{ first?: boolean }>()
const emit = defineEmits<{ done: [email: string]; cancel: [] }>()
const mail = useMail()
const ui = useUi()
const id = useId()

const presets = ref<ProviderPreset[]>([])
const oauth = ref<OauthStatus>({ google: false, microsoft: false })
const step = ref<'address' | 'provider' | 'sign-in'>('address')
const email = ref('')
const name = ref('')
/** The part of the address that did not tell its provider. */
const unknown = ref('')
const preset = shallowRef<ProviderPreset | null>(null)
/** The address told the provider, so nobody had to choose one. */
const recognised = ref(false)
/** The address is known, so the sign-in does not ask for it. */
const settled = ref(false)
const wanted = ref<AuthKind | null>(null)
const busy = ref(false)
const error = ref('')
const root = ref<HTMLElement>()
let turn = 0
let gone = false

const browser = computed(() => (preset.value && BROWSER[preset.value.provider]) || null)
const registered = computed(() => !!browser.value && oauth.value[browser.value])
const way = computed(() => {
  const ways = preset.value?.signIn ?? []
  const auth = wanted.value ?? (registered.value ? 'oauth' : 'password')
  return ways.find((w) => w.auth === auth) ?? ways[0]
})
const other = computed(() =>
  registered.value ? preset.value?.signIn.find((w) => w !== way.value) : undefined,
)
/** Changes with everything that puts other controls on the page. */
const page = computed(() =>
  step.value === 'sign-in' ? `${way.value?.auth} ${registered.value}` : step.value,
)
const title = computed(() => {
  if (step.value === 'address') return 'Add an account'
  if (step.value === 'provider')
    return unknown.value ? `Who provides ${unknown.value}?` : 'Who provides your email?'
  if (preset.value?.provider === 'custom') return 'Connect another account'
  // "Gmail or Google Workspace": the address tells which of the two it is.
  const [home, work] = preset.value!.name.split(' or ')
  if (!work || !settled.value) return `Connect ${preset.value!.name}`
  return `Connect ${recognised.value ? home : work}`
})

/** The first thing to fill in or press, so that the focus never falls back to the page. */
async function focusStart() {
  await nextTick()
  // The page before may have been scrolled down, and this one starts at its heading.
  root.value?.closest('main')?.scrollTo({ top: 0 })
  const start = ['input[type=email]', '[data-start]', 'form input', 'li button', 'button']
    .map((what) => root.value?.querySelector<HTMLElement>(what))
    .find(Boolean)
  start?.focus()
  // Typing replaces the address that was there.
  if (start instanceof HTMLInputElement) start.select()
}
watch(page, focusStart)

onMounted(async () => {
  void focusStart()
  const failed = (e: unknown) => void (error.value = toAppError(e).message)
  // Apart, so that the providers are listed even if saved sign-ins cannot be read.
  await Promise.all([
    useBackend()
      .presets()
      .then((list) => (presets.value = list), failed),
    useBackend()
      .oauthStatus()
      .then((status) => (oauth.value = status), failed),
  ])
})
onBeforeUnmount(() => (gone = true))

function show(next: typeof step.value) {
  turn++
  busy.value = false
  error.value = ''
  step.value = next
}

/** Opens the sign-in of the provider chosen, or of the one that the address tells. */
async function signInTo(address: string | null, chosen?: ProviderPreset) {
  const mine = ++turn
  busy.value = true
  error.value = ''
  try {
    const found = address
      ? await useBackend().accountPresetFor(address, chosen?.provider ?? null)
      : chosen!
    if (mine !== turn) return
    if (address) email.value = address
    if (!chosen && found.provider === 'custom') {
      unknown.value = address!.split('@').at(-1)!
      return show('provider')
    }
    preset.value = found
    recognised.value = !chosen
    settled.value = !!address
    wanted.value = null
    show('sign-in')
  } catch (e) {
    if (mine !== turn) return
    busy.value = false
    error.value = toAppError(e).message
  }
}

function choose(chosen: ProviderPreset) {
  const address = addressIn(email.value)
  void signInTo(address && !mail.isConnected(address) ? address : null, chosen)
}

function chooseFirst() {
  unknown.value = ''
  show('provider')
}

function back() {
  if (step.value === 'address') emit('cancel')
  else show(step.value === 'sign-in' && !recognised.value ? 'provider' : 'address')
}

/** An account can still be added while the person leaves, and must show up then too. */
function finish(address: string) {
  if (gone) mail.loadBasics().catch(ui.reportError)
  else emit('done', address)
}

function saved(status: OauthStatus) {
  oauth.value = status
  wanted.value = null
}
</script>

<template>
  <!-- A new element for each page, so that its name is read out when the focus gets there. -->
  <div :key="page" ref="root" role="group" :aria-labelledby="`${id}-title`">
    <button
      v-if="!first || step !== 'address'"
      type="button"
      class="mb-4 inline-flex items-center gap-1.5 text-ink-3 hover:text-ink"
      @click="back"
    >
      <ArrowLeft class="size-4" aria-hidden="true" />Back
    </button>
    <slot v-if="props.first && step === 'address'" name="before" :title-id="`${id}-title`" />
    <h2 v-else :id="`${id}-title`" class="text-lg font-semibold wrap-anywhere">{{ title }}</h2>

    <AddressStep
      v-if="step === 'address'"
      v-model:email="email"
      class="mt-5"
      :busy="busy"
      :large="first"
      @next="signInTo($event)"
      @choose="chooseFirst"
    />
    <template v-else-if="step === 'provider'">
      <p v-if="unknown" class="mt-1 max-w-[62ch] text-ink-2">
        Companies often use Google or Microsoft. If you are not sure, ask whoever set up your email.
      </p>
      <ProviderStep class="mt-4" :presets="presets" :oauth="oauth" @choose="choose" />
    </template>
    <template v-else-if="preset && way">
      <p v-if="settled" class="mt-1 text-ink-2">
        <span class="selectable wrap-anywhere">{{ email }}</span>
        <button type="button" class="link ml-2" @click="show('address')">Change</button>
      </p>
      <PasswordStep
        v-if="way.auth === 'password'"
        v-model:email="email"
        v-model:name="name"
        class="mt-5"
        v-bind="{ preset, way, settled, finish }"
      />
      <BrowserStep
        v-else-if="browser && registered"
        v-model:email="email"
        v-model:name="name"
        class="mt-5"
        :provider="browser"
        v-bind="{ way, settled, finish }"
      />
      <div v-else class="mt-5 max-w-[62ch]">
        <p class="font-medium">This copy of Sortwren cannot sign in to Microsoft yet</p>
        <p class="mt-1 text-ink-2">
          Microsoft accepts no passwords from mail apps, so there is no other way to connect this
          account for now.
        </p>
        <Btn variant="primary" class="mt-4" data-start @click="show('address')"
          >Use another address</Btn
        >
      </div>
      <button
        v-if="other"
        type="button"
        class="mt-5 block font-medium text-accent-ink hover:underline"
        @click="wanted = other.auth"
      >
        {{
          other.auth === 'password'
            ? 'Use an app password instead'
            : 'Sign in with the browser instead'
        }}
      </button>
      <OwnRegistration
        v-else-if="browser && !registered"
        class="mt-8"
        :provider="browser"
        @saved="saved"
      />
    </template>
    <p v-if="error" class="mt-4 max-w-[62ch] text-danger" role="alert">{{ error }}</p>
    <slot v-if="props.first && step === 'address'" name="after" />
  </div>
</template>
