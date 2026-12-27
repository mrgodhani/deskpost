<script setup lang="ts">
import { ArrowLeft, CircleAlert, CircleCheck, ExternalLink, Mail } from '@lucide/vue'
import { computed, onBeforeUnmount, onMounted, reactive, ref, useId } from 'vue'
import { toAppError, useBackend } from '@/lib/api'
import { isEmail } from '@/lib/format'
import type {
  AccountInput,
  ConnectionReport,
  MailProvider,
  OauthProvider,
  OauthStatus,
  ProviderPreset,
  ServerConfig,
} from '@/lib/types'
import { useMail } from '@/stores/mail'
import { useUi } from '@/stores/ui'
import Btn from '../ui/Btn.vue'

const emit = defineEmits<{ done: []; cancel: [] }>()
const mail = useMail()
const ui = useUi()
const id = useId()

const presets = ref<ProviderPreset[]>([])
const oauth = ref<OauthStatus>({ google: false, microsoft: false })
const preset = ref<ProviderPreset | null>(null)
const method = ref<'oauth' | 'password'>('password')
const advanced = ref(false)
const busy = ref<'test' | 'oauth' | null>(null)
const report = ref<ConnectionReport | null>(null)
const error = ref('')
const clientId = ref('')
const clientSecret = ref('')

const server = (port: number): ServerConfig => ({ host: '', port, tls: 'implicit' })
const form = reactive<AccountInput>({
  provider: 'custom',
  email: '',
  displayName: '',
  username: '',
  password: '',
  imap: server(993),
  smtp: server(465),
})
const touched = reactive({ email: false })

const way = computed(() => preset.value?.signIn.find((w) => w.auth === method.value))
const oauthProvider = computed<OauthProvider | null>(
  () =>
    (({ gmail: 'google', outlook: 'microsoft' }) as Partial<Record<MailProvider, OauthProvider>>)[
      preset.value?.provider ?? 'custom'
    ] ?? null,
)
const oauthReady = computed(() => !!oauthProvider.value && oauth.value[oauthProvider.value])
const brand = computed(() => (oauthProvider.value === 'google' ? 'Google' : 'Microsoft'))
const emailError = computed(() =>
  touched.email && !isEmail(form.email) ? 'Enter a full address, such as name@example.com' : '',
)
const complete = computed(
  () => isEmail(form.email) && !!form.password && !!form.imap.host && !!form.smtp.host,
)
const secretLabel = computed(() =>
  preset.value?.provider === 'proton'
    ? 'Bridge password'
    : preset.value?.provider === 'custom'
      ? 'Password'
      : 'App password',
)

onMounted(async () => {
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
onBeforeUnmount(() => {
  if (busy.value === 'oauth') void useBackend().cancelOauth().catch(ui.reportError)
  form.password = ''
  clientSecret.value = ''
})

const openPage = (url: string) => useBackend().openExternal(url).catch(ui.reportError)

function choose(next: ProviderPreset) {
  preset.value = next
  method.value = next.signIn[0]!.auth
  if (next.provider === 'gmail' && !oauth.value.google) method.value = 'password'
  Object.assign(form, {
    provider: next.provider,
    imap: { ...(next.imap ?? server(993)) },
    smtp: { ...(next.smtp ?? server(465)) },
  })
  advanced.value = next.provider === 'custom'
  report.value = null
  error.value = ''
  void followAddress()
}

/** Some providers have several servers, and only the address tells which. */
async function useServersOfAddress() {
  const current = preset.value
  const email = form.email.trim()
  if (!current || !isEmail(email)) return
  const next = await useBackend().accountPresetFor(email, current.provider)
  if (preset.value !== current || form.email.trim() !== email) return
  for (const kind of ['imap', 'smtp'] as const) {
    const before = current[kind]
    const now = form[kind]
    // Whatever differs from the last suggestion was changed by hand.
    const untouched =
      before?.host === now.host && before.port === now.port && before.tls === now.tls
    if (untouched && next[kind]) form[kind] = { ...next[kind] }
  }
  preset.value = next
}

const followAddress = () =>
  useServersOfAddress().catch((e: unknown) => void (error.value = toAppError(e).message))

function leaveEmail() {
  touched.email = !!form.email
  void followAddress()
}

function back() {
  if (!preset.value) return emit('cancel')
  if (busy.value === 'oauth') void useBackend().cancelOauth().catch(ui.reportError)
  preset.value = null
  form.password = ''
  error.value = ''
}

async function finish(email: string) {
  await mail.loadBasics()
  mail.go('inbox', { account: null })
  ui.toast(`${email} added. Recent mail is on its way.`)
  emit('done')
}

async function connect() {
  touched.email = true
  if (!complete.value || busy.value) return
  busy.value = 'test'
  report.value = null
  error.value = ''
  try {
    await useServersOfAddress()
    const input: AccountInput = {
      ...form,
      email: form.email.trim(),
      username: form.username.trim() || form.email.trim(),
      displayName: form.displayName.trim() || form.email.split('@')[0]!,
    }
    const result = await useBackend().testAccount(input)
    report.value = result
    if (!result.imap.ok || !result.smtp.ok) return
    const account = await useBackend().addAccount(input)
    form.password = ''
    await finish(account.email)
  } catch (e) {
    error.value = toAppError(e).message
  } finally {
    busy.value = null
  }
}

async function signIn() {
  touched.email = true
  if (!oauthProvider.value || busy.value || !isEmail(form.email)) return
  busy.value = 'oauth'
  error.value = ''
  try {
    const account = await useBackend().addOauthAccount(
      oauthProvider.value,
      form.email.trim(),
      form.displayName.trim() || form.email.split('@')[0]!,
    )
    await finish(account.email)
  } catch (e) {
    const failure = toAppError(e)
    if (failure.code !== 'oauth_cancelled') error.value = failure.message
  } finally {
    busy.value = null
  }
}

async function saveClient() {
  if (!oauthProvider.value) return
  error.value = ''
  try {
    oauth.value = await useBackend().setOauthClient(
      oauthProvider.value,
      clientId.value.trim() || null,
      clientSecret.value.trim() || null,
    )
    clientId.value = clientSecret.value = ''
  } catch (e) {
    error.value = toAppError(e).message
  }
}

const label = 'mb-1 block font-medium'
</script>

<template>
  <div>
    <button
      type="button"
      class="mb-4 inline-flex items-center gap-1.5 text-ink-3 hover:text-ink"
      @click="back"
    >
      <ArrowLeft class="size-4" aria-hidden="true" />{{ preset ? 'All providers' : 'Back' }}
    </button>

    <template v-if="!preset">
      <h2 class="text-lg font-semibold">Who provides your email?</h2>
      <ul class="mt-4 border-t border-line">
        <li v-for="p in presets" :key="p.provider" class="border-b border-line">
          <button
            type="button"
            class="flex h-12 w-full items-center gap-3 px-2 text-left transition-colors hover:bg-hover"
            @click="choose(p)"
          >
            <span
              class="grid size-7 place-items-center rounded-md bg-active text-sm font-semibold text-ink-2"
              aria-hidden="true"
              ><Mail v-if="p.provider === 'custom'" class="size-4" :stroke-width="1.75" /><template
                v-else
                >{{ p.name[0] }}</template
              ></span
            >
            <span class="flex-1 font-medium">{{ p.name }}</span>
            <span class="text-ink-3"
              >{{
                p.signIn[0]!.auth === 'oauth'
                  ? 'Browser sign-in'
                  : p.provider === 'custom'
                    ? 'Server settings'
                    : p.provider === 'proton'
                      ? 'Needs Bridge'
                      : 'App password'
              }}{{ p.signIn.length > 1 ? ' or app password' : '' }}</span
            >
          </button>
        </li>
      </ul>
    </template>

    <template v-else>
      <h2 class="text-lg font-semibold">
        Connect {{ preset.name === 'Other (IMAP and SMTP)' ? 'another account' : preset.name }}
      </h2>
      <div
        v-if="preset.signIn.length > 1"
        class="mt-3 inline-flex rounded-md bg-sunken p-0.5"
        role="group"
        aria-label="Sign-in method"
      >
        <button
          v-for="{ auth: m } in preset.signIn"
          :key="m"
          type="button"
          :aria-pressed="method === m"
          class="h-7 rounded px-3 font-medium text-ink-3 hover:text-ink aria-pressed:bg-raised aria-pressed:text-ink aria-pressed:shadow-xs"
          @click="method = m"
        >
          {{ m === 'oauth' ? 'Browser sign-in' : 'App password' }}
        </button>
      </div>

      <template v-if="way">
        <p class="mt-3 max-w-[62ch] text-ink-2">
          {{ way.instructions }}
          <button
            v-if="way.helpUrl"
            type="button"
            class="link inline-flex items-center gap-1"
            @click="openPage(way.helpUrl)"
          >
            Show me how<ExternalLink class="size-3.5" aria-hidden="true" />
          </button>
        </p>
        <Btn v-if="way.passwordPage" class="mt-3" @click="openPage(way.passwordPage.url)"
          >Open {{ way.passwordPage.name }}<ExternalLink aria-hidden="true"
        /></Btn>
      </template>

      <div v-if="method === 'password' || oauthReady" class="mt-5 max-w-md">
        <label :for="`${id}-email`" :class="label">Email address</label>
        <input
          :id="`${id}-email`"
          v-model="form.email"
          type="email"
          class="field"
          autocomplete="email"
          spellcheck="false"
          :aria-invalid="!!emailError"
          :aria-describedby="emailError ? `${id}-email-error` : undefined"
          @blur="leaveEmail"
        />
        <p v-if="emailError" :id="`${id}-email-error`" class="mt-1 text-sm text-danger">
          {{ emailError }}
        </p>

        <label :for="`${id}-name`" :class="[label, 'mt-4']">Your name</label>
        <input
          :id="`${id}-name`"
          v-model="form.displayName"
          class="field"
          autocomplete="name"
          placeholder="Shown on messages you send"
        />
      </div>

      <div v-if="method === 'oauth'" class="mt-4 max-w-md">
        <template v-if="oauthReady">
          <div class="mt-5 flex gap-2">
            <Btn variant="primary" :loading="busy === 'oauth'" @click="signIn">{{
              busy === 'oauth' ? 'Waiting for your browser' : `Sign in with ${brand}`
            }}</Btn>
            <Btn
              v-if="busy === 'oauth'"
              variant="ghost"
              @click="useBackend().cancelOauth().catch(ui.reportError)"
              >Cancel</Btn
            >
          </div>
          <p class="mt-3 text-ink-3">
            You sign in on {{ brand }}'s own page. Sortwren never sees your password.
          </p>
        </template>
        <form v-else @submit.prevent="saveClient">
          <p class="rounded-md bg-warn-soft px-3 py-2.5 text-warn">
            This copy of Sortwren has no {{ brand }} registration yet, so browser sign-in needs a
            client ID.
          </p>
          <label :for="`${id}-client`" :class="[label, 'mt-4']">{{ brand }} OAuth client ID</label>
          <input
            :id="`${id}-client`"
            v-model="clientId"
            class="field"
            spellcheck="false"
            autocomplete="off"
            required
          />
          <p class="mt-1.5 text-ink-3">
            Register a desktop app with {{ brand }} and paste its client ID.
          </p>
          <template v-if="oauthProvider === 'google'">
            <label :for="`${id}-secret`" :class="[label, 'mt-4']">Google client secret</label>
            <input
              :id="`${id}-secret`"
              v-model="clientSecret"
              type="password"
              class="field"
              autocomplete="off"
              required
            />
            <p class="mt-1.5 text-ink-3">
              Google issues it with the client ID. Kept in your computer's credential store.
            </p>
          </template>
          <Btn
            type="submit"
            variant="primary"
            class="mt-4"
            :disabled="!clientId.trim() || (oauthProvider === 'google' && !clientSecret.trim())"
            >Save registration</Btn
          >
        </form>
      </div>

      <form v-else class="mt-4 max-w-md" novalidate @submit.prevent="connect">
        <label :for="`${id}-password`" :class="label">{{ secretLabel }}</label>
        <input
          :id="`${id}-password`"
          v-model="form.password"
          type="password"
          class="field"
          autocomplete="off"
        />
        <p class="mt-1.5 text-ink-3">
          Kept in your computer's credential store, not in Sortwren's files.
        </p>

        <button
          v-if="preset.provider !== 'custom'"
          type="button"
          class="mt-4 block font-medium text-accent-ink hover:underline"
          :aria-expanded="advanced"
          @click="advanced = !advanced"
        >
          {{ advanced ? 'Hide server settings' : 'Server settings' }}
        </button>
        <div v-if="advanced" class="mt-4 space-y-4">
          <div>
            <label :for="`${id}-user`" :class="label">Username</label>
            <input
              :id="`${id}-user`"
              v-model="form.username"
              class="field"
              spellcheck="false"
              autocomplete="off"
              placeholder="Same as your email address"
            />
          </div>
          <fieldset
            v-for="kind in ['imap', 'smtp'] as const"
            :key="kind"
            class="grid grid-cols-[1fr_5rem_9rem] gap-2 max-sm:grid-cols-1"
          >
            <legend class="mb-1 font-medium">
              {{ kind === 'imap' ? 'Incoming mail (IMAP)' : 'Outgoing mail (SMTP)' }}
            </legend>
            <input
              v-model.trim="form[kind].host"
              class="field"
              spellcheck="false"
              :aria-label="`${kind.toUpperCase()} server`"
              :placeholder="`${kind}.example.com`"
            />
            <input
              v-model.number="form[kind].port"
              type="number"
              min="1"
              max="65535"
              class="field"
              :aria-label="`${kind.toUpperCase()} port`"
            />
            <select
              v-model="form[kind].tls"
              class="field"
              :aria-label="`${kind.toUpperCase()} security`"
            >
              <option value="implicit">TLS</option>
              <option value="starttls">STARTTLS</option>
              <option value="loopback">Local bridge</option>
            </select>
          </fieldset>
        </div>

        <ul v-if="report" class="mt-5 space-y-2" role="status">
          <li
            v-for="(r, kind) in { 'Incoming mail': report.imap, 'Outgoing mail': report.smtp }"
            :key="kind"
            class="flex gap-2"
          >
            <component
              :is="r.ok ? CircleCheck : CircleAlert"
              class="mt-0.5 size-4 shrink-0"
              :class="r.ok ? 'text-ok' : 'text-danger'"
              aria-hidden="true"
            />
            <span
              ><span class="font-medium">{{ kind }}:</span> {{ r.message }}</span
            >
          </li>
        </ul>
        <Btn
          type="submit"
          variant="primary"
          class="mt-5"
          :loading="busy === 'test'"
          :disabled="!complete"
          >{{ busy === 'test' ? 'Checking the connection' : 'Connect' }}</Btn
        >
      </form>
    </template>
    <p v-if="error" class="mt-4 max-w-[62ch] text-danger" role="alert">{{ error }}</p>
  </div>
</template>
