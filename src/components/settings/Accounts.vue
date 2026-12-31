<script setup lang="ts">
import { ChevronDown, Plus } from '@lucide/vue'
import { defineAsyncComponent, nextTick, ref } from 'vue'
import { useBackend } from '@/lib/api'
import { restoreFocus } from '@/lib/focus'
import { relative } from '@/lib/format'
import type { Account, AccountPatch } from '@/lib/types'
import { useCompose } from '@/stores/compose'
import { useMail } from '@/stores/mail'
import { useUi } from '@/stores/ui'
import Btn from '../ui/Btn.vue'
import Modal from '../ui/Modal.vue'
import Section from './Section.vue'

/** Loaded when it is opened, so that starting has less to read. */
const AddAccount = defineAsyncComponent(() => import('./AddAccount.vue'))

const mail = useMail()
const compose = useCompose()
const ui = useUi()
const adding = ref(false)
const addButton = ref<InstanceType<typeof Btn>>()
const open = ref<string | null>(null)
const removing = ref<Account | null>(null)
const busy = ref(false)

function status(id: string) {
  const s = mail.sync[id]
  if (!s) return { text: 'Not checked yet', bad: false }
  if (s.phase === 'error') return { text: s.message ?? 'Could not connect', bad: true }
  if (s.phase === 'syncing') return { text: 'Checking for mail', bad: false }
  if (s.phase === 'offline') return { text: 'Offline', bad: false }
  return {
    text: s.lastSuccess ? `Checked ${relative(s.lastSuccess)}` : 'Not checked yet',
    bad: false,
  }
}

async function cancel() {
  adding.value = false
  await nextTick()
  addButton.value?.$el.focus()
}

async function added(email: string) {
  try {
    await mail.loadBasics()
  } catch (error) {
    ui.reportError(error)
  }
  adding.value = false
  mail.go('inbox', { account: null })
  ui.toast(`${email} added. Recent mail is on its way.`)
  await nextTick()
  restoreFocus(document.querySelector('#conversations'))
}

async function patch(account: Account, change: AccountPatch) {
  try {
    const next = await useBackend().updateAccount(account.id, change)
    mail.accounts = mail.accounts.map((a) => (a.id === next.id ? next : a))
    ui.toast('Saved', { ms: 2000 })
  } catch (error) {
    ui.reportError(error)
  }
}

async function remove() {
  const account = removing.value
  if (!account) return
  busy.value = true
  try {
    await compose.removing(account.id, async () => {
      await useBackend().removeAccount(account.id)
      mail.accounts = mail.accounts.filter((a) => a.id !== account.id)
      if (mail.accountId === account.id) mail.accountId = null
    })
    removing.value = null
    ui.toast(`${account.email} removed`)
    // All of that shows at once. Loading everything again can wait for a sync.
    void mail.loadBasics().then(mail.changed).catch(ui.reportError)
    await nextTick()
    // The button that opened the dialog went with the account.
    restoreFocus(addButton.value?.$el)
  } catch (error) {
    ui.reportError(error)
  } finally {
    busy.value = false
  }
}
/** Removing cannot be stopped once it has begun. */
const keep = () => {
  if (!busy.value) removing.value = null
}
</script>

<template>
  <AddAccount v-if="adding" @done="added" @cancel="cancel" />
  <template v-else>
    <Section
      title="Email accounts"
      note="Mail is copied to this computer and stays in sync with your provider."
    >
      <template #action
        ><Btn ref="addButton" variant="primary" @click="adding = true"
          ><Plus aria-hidden="true" />Add account</Btn
        ></template
      >
      <ul v-if="mail.accounts.length" class="border-t border-line">
        <li v-for="a in mail.accounts" :key="a.id" class="border-b border-line">
          <button
            type="button"
            class="flex w-full items-center gap-3 px-1 py-3 text-left"
            :aria-expanded="open === a.id"
            @click="open = open === a.id ? null : a.id"
          >
            <span
              class="grid size-8 place-items-center rounded-md bg-active font-semibold text-ink-2"
              aria-hidden="true"
              >{{ a.email[0]!.toUpperCase() }}</span
            >
            <span class="min-w-0 flex-1"
              ><span class="block truncate font-medium">{{ a.email }}</span
              ><span
                class="block truncate"
                :class="status(a.id).bad ? 'text-danger' : 'text-ink-3'"
                >{{ status(a.id).text }}</span
              ></span
            >
            <ChevronDown
              class="size-4 text-ink-3 transition-transform"
              :class="open === a.id && 'rotate-180'"
              aria-hidden="true"
            />
          </button>
          <div v-if="open === a.id" class="max-w-lg pt-1 pb-5 pl-12">
            <label :for="`name-${a.id}`" class="mb-1 block font-medium">Your name</label>
            <input
              :id="`name-${a.id}`"
              class="field"
              :value="a.displayName"
              @change="patch(a, { displayName: ($event.target as HTMLInputElement).value.trim() })"
            />
            <label :for="`sig-${a.id}`" class="mt-4 mb-1 block font-medium">Signature</label>
            <textarea
              :id="`sig-${a.id}`"
              class="field"
              rows="3"
              :value="a.signature"
              @change="patch(a, { signature: ($event.target as HTMLTextAreaElement).value })"
            />
            <dl class="selectable mt-4 grid grid-cols-[6rem_1fr] gap-y-1 text-ink-2">
              <dt class="text-ink-3">Incoming</dt>
              <dd>{{ a.imap.host }}, port {{ a.imap.port }}</dd>
              <dt class="text-ink-3">Outgoing</dt>
              <dd>{{ a.smtp.host }}, port {{ a.smtp.port }}</dd>
              <dt class="text-ink-3">Sign-in</dt>
              <dd>Password protected by your credential store</dd>
            </dl>
            <Btn variant="danger" class="mt-5" @click="removing = a">Remove account</Btn>
          </div>
        </li>
      </ul>
      <div v-else class="border-y border-line py-12 text-center">
        <p class="font-medium">No accounts yet</p>
        <p class="mt-1 text-ink-3">
          Gmail, iCloud, Yahoo, AOL, Fastmail, Proton, Zoho, GMX and others that accept a password
          over IMAP.
        </p>
      </div>
    </Section>
  </template>
  <Modal v-if="removing" title="Remove this account?" @close="keep">
    <p class="px-5 pt-2 text-ink-2">
      Mail from {{ removing.email }} and its saved sign-in will be erased from this computer.
      Drafts, including one you have open, and messages waiting to send are erased too. Nothing
      changes at your provider.
    </p>
    <div class="flex justify-end gap-2 p-5">
      <Btn :disabled="busy" @click="keep">Keep account</Btn
      ><Btn variant="danger" :loading="busy" @click="remove">Remove account</Btn>
    </div>
  </Modal>
</template>
