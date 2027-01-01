<script setup lang="ts">
import { Check, ChevronDown, ExternalLink, Info } from '@lucide/vue'
import { computed, nextTick, onMounted, reactive, ref } from 'vue'
import { toAppError, useBackend } from '@/lib/api'
import { isFocusFree } from '@/lib/focus'
import type { AiProvider, AiProviderState, AiProviderSettings } from '@/lib/types'
import { useAi } from '@/stores/ai'
import { useMail } from '@/stores/mail'
import { useSettings } from '@/stores/settings'
import { useUi } from '@/stores/ui'
import Btn from '../ui/Btn.vue'
import Modal from '../ui/Modal.vue'
import Switch from '../ui/Switch.vue'
import Fold from './Fold.vue'
import Row from './Row.vue'
import Section from './Section.vue'

const ai = useAi()
const mail = useMail()
const settings = useSettings()
const ui = useUi()
const open = ref<AiProvider | null>(null)
const keys = reactive<Partial<Record<AiProvider, string>>>({})
const models = reactive<Partial<Record<AiProvider, string[]>>>({})
const busy = ref<AiProvider | null>(null)
const problem = reactive<Partial<Record<AiProvider, string>>>({})
/** What the person is asked to agree to: this account, and this provider only. */
const optIn = ref<{ id: string; email: string; provider: AiProvider; name: string } | null>(null)

onMounted(() => ai.load().catch(ui.reportError))

const label = (p: AiProviderState) =>
  p.ready ? 'Ready' : p.hasKey ? (p.blockedReason ?? 'Not ready') : 'No key'
const usable = computed(() => ai.active !== null)
/** Known without the credential store, so that who gets the mail is always named. */
const NAMES: Record<AiProvider, string> = {
  openai: 'OpenAI',
  anthropic: 'Anthropic',
  gemini: 'Google Gemini',
  openrouter: 'OpenRouter',
}
/** The saved default stays visible when it is not ready, so it can be replaced. */
const chosen = computed(
  () => settings.values.defaultAiProvider ?? ai.active?.settings.provider ?? '',
)
const choices = computed(() =>
  ai.providers.filter((p) => p.ready || p.settings.provider === settings.values.defaultAiProvider),
)

/** Losing a provider also ends its use as the default and for automatic sorting. */
const reload = () => Promise.all([ai.load(), settings.load(), mail.loadBasics()])

async function toggle(p: AiProvider, hasKey: boolean) {
  open.value = open.value === p ? null : p
  if (open.value === p && hasKey && !models[p]) {
    try {
      models[p] = await useBackend().aiModels(p)
    } catch {
      models[p] = [] // The saved model names stay usable without the list.
    }
  }
}

async function saveKey(p: AiProvider) {
  const key = keys[p]?.trim()
  if (!key) return
  busy.value = p
  problem[p] = ''
  try {
    const result = await useBackend().setAiKey(p, key)
    if (!result.ok) return void (problem[p] = result.message)
    keys[p] = ''
    await reload()
    ui.toast(result.message)
  } catch (error) {
    problem[p] = toAppError(error).message
  } finally {
    busy.value = null
  }
}

/** The provider whose key the person is asked about. */
const removing = ref<{ provider: AiProvider; name: string } | null>(null)
const clearing = ref(false)
async function removeKey() {
  const asked = removing.value
  if (!asked) return
  clearing.value = true
  try {
    await useBackend().clearAiKey(asked.provider)
    removing.value = null
    ui.toast(`${asked.name} key removed from this computer`)
  } catch (error) {
    ui.reportError(error)
  } finally {
    clearing.value = false
  }
  // Also when the key is still there: what relied on it has ended by then.
  await reload().catch(ui.reportError)
  await nextTick()
  // The button that asked went with the key.
  if (isFocusFree()) document.getElementById(`key-${asked.provider}`)?.focus()
}

async function change(p: AiProviderState, patch: Partial<AiProviderSettings>) {
  try {
    await useBackend().saveAiSettings({ ...p.settings, ...patch })
    await reload()
  } catch (error) {
    ui.reportError(error)
  }
}

const agreeing = ref(false)
function ask(account: { id: string; email: string }) {
  if (!ai.active) return
  const { settings: chosen, name } = ai.active
  optIn.value = { id: account.id, email: account.email, provider: chosen.provider, name }
}

/** On only for the provider that was agreed to. Null switches it off. */
async function autoSort(id: string, provider: AiProvider | null) {
  try {
    const next = await useBackend().updateAccount(id, {
      aiAutoSort: provider !== null,
      aiAutoSortProvider: provider,
    })
    mail.accounts = mail.accounts.map((a) => (a.id === id ? next : a))
    return true
  } catch (error) {
    ui.reportError(error)
    return false
  }
}
async function agree() {
  const asked = optIn.value
  if (!asked) return
  agreeing.value = true
  if ((await autoSort(asked.id, asked.provider)) && optIn.value?.id === asked.id) optIn.value = null
  agreeing.value = false
}
const visit = (url: string) => void useBackend().openExternal(url).catch(ui.reportError)
</script>

<template>
  <Section
    title="Your keys"
    note="Deskpost’s own AI is off until you add a key. Its requests go straight from this computer to the provider, on your own account. Agents do not use these keys."
  >
    <ul class="border-t border-line">
      <li v-for="p in ai.providers" :key="p.settings.provider" class="border-b border-line">
        <button
          type="button"
          class="flex w-full items-center gap-3 px-1 py-3 text-left"
          :aria-expanded="open === p.settings.provider"
          @click="toggle(p.settings.provider, p.hasKey)"
        >
          <span class="min-w-0 flex-1"
            ><span class="block font-medium">{{ p.name }}</span
            ><span
              class="block"
              :class="p.blockedReason ? 'text-warn' : p.ready ? 'text-ok' : 'text-ink-3'"
              >{{ label(p) }}</span
            ></span
          >
          <span
            v-if="p.ready && ai.active?.settings.provider === p.settings.provider"
            class="text-sm text-ink-3"
            >Used by default</span
          >
          <ChevronDown
            class="size-4 text-ink-3 transition-transform"
            :class="open === p.settings.provider && 'rotate-180'"
            aria-hidden="true"
          />
        </button>

        <div v-if="open === p.settings.provider" class="max-w-2xl px-1 pb-6">
          <form class="flex items-end gap-2" @submit.prevent="saveKey(p.settings.provider)">
            <div class="flex-1">
              <label :for="`key-${p.settings.provider}`" class="mb-1 block font-medium">{{
                p.hasKey ? 'Replace API key' : 'API key'
              }}</label>
              <input
                :id="`key-${p.settings.provider}`"
                v-model="keys[p.settings.provider]"
                type="password"
                class="field"
                autocomplete="off"
                spellcheck="false"
                :aria-invalid="!!problem[p.settings.provider]"
                :placeholder="p.hasKey ? 'Paste a new key' : 'Paste your key'"
              />
            </div>
            <Btn
              type="submit"
              :variant="p.hasKey ? 'secondary' : 'primary'"
              :loading="busy === p.settings.provider"
              :disabled="!keys[p.settings.provider]?.trim()"
              >Check and save</Btn
            >
            <Btn
              v-if="p.hasKey"
              variant="danger"
              @click="removing = { provider: p.settings.provider, name: p.name }"
              >Remove</Btn
            >
          </form>
          <p v-if="problem[p.settings.provider]" class="mt-2 text-sm text-danger" role="alert">
            {{ problem[p.settings.provider] }}
          </p>
          <p class="mt-1.5 text-ink-3">
            Saved on this computer, protected by your system.
            <button type="button" class="link" @click="visit(p.keysUrl)">
              Get a key from {{ p.name }}
            </button>
          </p>

          <div
            class="mt-4 rounded-md px-3 py-2.5"
            :class="p.blockedReason ? 'bg-warn-soft text-warn' : 'bg-sunken text-ink-2'"
          >
            <div :id="`conditions-${p.settings.provider}`" class="max-w-[56ch] text-pretty">
              <p>
                Deskpost sends no mail to {{ p.name }} until you confirm this. It cannot check your
                account, so it relies on your answer.
              </p>
              <ul class="mt-2 list-disc space-y-1 pl-5">
                <li v-for="c in p.conditions" :key="c">{{ c }}</li>
              </ul>
            </div>
            <label v-if="p.hasKey" class="mt-3 flex items-start gap-2.5 font-medium">
              <input
                type="checkbox"
                class="mt-0.75 size-4 shrink-0"
                :aria-describedby="`conditions-${p.settings.provider}`"
                :checked="p.settings.conditionsConfirmed"
                @change="
                  change(p, { conditionsConfirmed: ($event.target as HTMLInputElement).checked })
                "
              />
              I confirm this for this key
            </label>
            <button
              type="button"
              class="link mt-2.5 inline-flex items-center gap-1"
              @click="visit(p.conditionsUrl)"
            >
              Read what {{ p.name }} says about this<ExternalLink
                class="size-3.5"
                aria-hidden="true"
              />
            </button>
          </div>

          <div v-if="p.hasKey" class="mt-5 grid max-w-xl grid-cols-2 gap-4">
            <div
              v-for="m in [
                ['fastModel', 'Model for sorting'],
                ['writingModel', 'Model for writing'],
              ] as const"
              :key="m[0]"
            >
              <label :for="`${m[0]}-${p.settings.provider}`" class="mb-1 block font-medium">{{
                m[1]
              }}</label>
              <input
                :id="`${m[0]}-${p.settings.provider}`"
                class="field"
                :list="`models-${p.settings.provider}`"
                spellcheck="false"
                :value="p.settings[m[0]]"
                @change="
                  change(p, {
                    [m[0]]: ($event.target as HTMLInputElement).value.trim() || p.settings[m[0]],
                  })
                "
              />
            </div>
            <datalist :id="`models-${p.settings.provider}`">
              <option v-for="name in models[p.settings.provider]" :key="name" :value="name" />
            </datalist>
          </div>

          <h3 class="mt-5 font-medium">Mail you send to {{ p.name }}</h3>
          <p class="mt-0.5 max-w-[56ch] text-pretty text-ink-2">{{ p.retention }}</p>
          <Fold class="mt-2" title="Privacy details">
            <div class="grid grid-cols-2 gap-x-8 gap-y-4 max-lg:grid-cols-1">
              <div>
                <h4 class="font-medium">What Deskpost sets on every request</h4>
                <ul class="mt-1.5 space-y-1.5 text-ink-2">
                  <li v-for="e in p.enforced" :key="e" class="flex gap-2">
                    <Check class="mt-0.75 size-4 shrink-0 text-ok" aria-hidden="true" />{{ e }}
                  </li>
                </ul>
              </div>
              <div>
                <h4 class="font-medium">What depends on {{ p.name }}</h4>
                <ul class="mt-1.5 space-y-1.5 text-ink-2">
                  <li v-for="l in p.limits" :key="l" class="flex gap-2">
                    <Info class="mt-0.75 size-4 shrink-0 text-ink-3" aria-hidden="true" />{{ l }}
                  </li>
                </ul>
                <button
                  type="button"
                  class="link mt-2 inline-flex items-center gap-1"
                  @click="visit(p.policyUrl)"
                >
                  Read their data policy<ExternalLink class="size-3.5" aria-hidden="true" />
                </button>
              </div>
            </div>
          </Fold>
        </div>
      </li>
    </ul>
  </Section>

  <Section title="How AI is used">
    <Row label="Default provider" note="Used when you choose Ask AI or Draft with AI.">
      <select
        class="field w-52!"
        aria-label="Default provider"
        :disabled="!ai.ready.length"
        :value="chosen"
        @change="
          settings.update({
            defaultAiProvider: ($event.target as HTMLSelectElement).value as AiProvider,
          })
        "
      >
        <option v-if="!choices.length" value="">Add a key first</option>
        <option v-for="p in choices" :key="p.settings.provider" :value="p.settings.provider">
          {{ p.name }}{{ p.ready ? '' : ' (not ready)' }}
        </option>
      </select>
    </Row>
    <Row
      label="Remove contact details first"
      note="Replaces email addresses and phone numbers. Card numbers, passwords, sign-in codes and the like are always replaced where Deskpost recognises them. It can miss some. Names and everything else are sent."
    >
      <Switch
        label="Remove contact details first"
        :model-value="settings.values.redactBeforeAi"
        @update:model-value="settings.update({ redactBeforeAi: $event })"
      />
    </Row>
  </Section>

  <Section
    title="Automatic AI sorting"
    note="Off by default. When on, new mail that is still unsorted is sent to the provider you agree to, without asking each time. Each request is listed under Privacy and data."
  >
    <Row
      v-for="a in mail.accounts"
      :key="a.id"
      :label="a.email"
      :note="
        a.aiAutoSort && a.aiAutoSortProvider
          ? `New mail goes to ${NAMES[a.aiAutoSortProvider]}.`
          : undefined
      "
    >
      <Switch
        :label="`Automatic AI sorting for ${a.email}`"
        :disabled="!usable && !a.aiAutoSort"
        :model-value="a.aiAutoSort"
        @update:model-value="$event ? ask(a) : autoSort(a.id, null)"
      />
    </Row>
    <p v-if="!mail.accounts.length" class="border-y border-line py-3 text-ink-3">
      Add an email account to choose where this applies.
    </p>
  </Section>

  <Modal
    v-if="removing"
    :title="`Remove the ${removing.name} key?`"
    :busy="clearing"
    @close="removing = null"
  >
    <p class="px-5 pt-2 text-ink-2">
      The key will be erased from this computer, and automatic AI sorting with
      {{ removing.name }} ends. The key stays valid at {{ removing.name }} until you delete it
      there.
    </p>
    <div class="flex justify-end gap-2 p-5">
      <Btn :disabled="clearing" @click="removing = null">Keep key</Btn
      ><Btn variant="danger" :loading="clearing" @click="removeKey">Remove key</Btn>
    </div>
  </Modal>
  <Modal
    v-if="optIn"
    title="Send new mail to AI automatically?"
    :busy="agreeing"
    @close="optIn = null"
  >
    <div class="space-y-3 px-5 pt-2 text-ink-2">
      <p>
        When mail arrives in {{ optIn.email }} and is still unsorted, Deskpost sends it to
        {{ optIn.name }} without showing you the request first. Earlier messages in the same
        conversation can go with it. Mail about sign-in codes or passwords is left out where
        Deskpost recognises it. It can miss some.
      </p>
      <p>
        This may include confidential mail and other people's information. Turn it on only if you
        are allowed to share that with {{ optIn.name }}. You can turn it off here at any time.
      </p>
    </div>
    <div class="flex justify-end gap-2 p-5">
      <Btn :disabled="agreeing" @click="optIn = null">Keep it off</Btn
      ><Btn variant="primary" :loading="agreeing" @click="agree">Turn on for this account</Btn>
    </div>
  </Modal>
</template>
