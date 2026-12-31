<script setup lang="ts">
import { Plus, Trash2 } from '@lucide/vue'
import { computed, onMounted, ref } from 'vue'
import { useBackend } from '@/lib/api'
import { plural } from '@/lib/format'
import { CATEGORY_COLORS, type Category, type Rule, type RuleField, type RuleOp } from '@/lib/types'
import { useMail } from '@/stores/mail'
import { useUi } from '@/stores/ui'
import Btn from '../ui/Btn.vue'
import Dot from '../ui/Dot.vue'
import IconBtn from '../ui/IconBtn.vue'
import Modal from '../ui/Modal.vue'
import Switch from '../ui/Switch.vue'
import Section from './Section.vue'

const mail = useMail()
const ui = useUi()
const rules = ref<Rule[]>([])
const editing = ref<Category | null>(null)
const removing = ref<Category | null>(null)
const rule = ref<Rule | null>(null)
/** How much of what this page asked for still runs, with loading everything again. */
const running = ref(0)
const busy = computed(() => running.value > 0)
/** Only the save or delete of the open dialog. Nothing else holds a dialog. */
const saving = ref(false)

const FIELDS: Record<RuleField, string> = {
  sender: 'Sender address',
  senderDomain: 'Sender domain',
  recipient: 'Recipient',
  subject: 'Subject',
  body: 'Message text',
  listId: 'Mailing list',
}
const OPS: Record<RuleOp, string> = {
  is: 'is',
  contains: 'contains',
  startsWith: 'starts with',
  endsWith: 'ends with',
}

const load = async () =>
  (rules.value = (await useBackend().rules()).sort((a, b) => a.position - b.position))
onMounted(() => load().catch(ui.reportError))

async function attempt(work: () => Promise<unknown>) {
  running.value++
  try {
    await work()
    await Promise.all([mail.loadBasics(), load()])
    await mail.refresh()
  } catch (error) {
    ui.reportError(error)
  } finally {
    running.value--
  }
}

const fromDialog = (work: () => Promise<void>) =>
  attempt(async () => {
    saving.value = true
    try {
      await work()
    } finally {
      saving.value = false
    }
  })

const saveCategory = () =>
  fromDialog(async () => {
    await useBackend().saveCategory({ ...editing.value!, name: editing.value!.name.trim() })
    editing.value = null
  })
const removeCategory = () =>
  fromDialog(async () => {
    const { id } = removing.value!
    await useBackend().deleteCategory(id)
    if (mail.categoryId === id) mail.categoryId = null
    removing.value = null
  })
const saveRule = () =>
  fromDialog(async () => {
    await useBackend().saveRule({ ...rule.value!, value: rule.value!.value.trim() })
    rule.value = null
  })
const flip = (r: Rule, enabled: boolean) => attempt(() => useBackend().saveRule({ ...r, enabled }))
const removeRule = (r: Rule) =>
  attempt(async () => {
    await useBackend().deleteRule(r.id)
    const run = () => attempt(() => useBackend().saveRule({ ...r, id: 0 }))
    ui.offerUndo(run)
    ui.toast('Rule deleted', { action: { label: 'Undo', run, undoes: true } })
  })
const resort = () =>
  attempt(async () =>
    ui.toast(
      `${plural(await useBackend().resort(), 'conversation')} moved to a different category`,
    ),
  )

const newCategory = () =>
  (editing.value = {
    id: '',
    name: '',
    color: CATEGORY_COLORS[mail.categories.length % CATEGORY_COLORS.length]!,
    description: '',
    position: mail.categories.length,
  })
const newRule = () =>
  (rule.value = {
    id: 0,
    field: 'senderDomain',
    op: 'is',
    value: '',
    categoryId: mail.categories[0]?.id ?? '',
    enabled: true,
    position: rules.value.length,
  })
</script>

<template>
  <Section
    title="Categories"
    note="Mail is sorted on this computer. Your own choice always wins, then your rules, then Sortwren's built-in checks."
  >
    <template #action
      ><Btn @click="newCategory"><Plus aria-hidden="true" />New category</Btn></template
    >
    <ul class="border-t border-line">
      <li
        v-for="c in mail.categories"
        :key="c.id"
        class="flex min-h-12 items-center gap-3 border-b border-line px-1 py-2"
      >
        <Dot :color="c.color" />
        <span class="w-32 shrink-0 truncate font-medium">{{ c.name }}</span>
        <span class="min-w-0 flex-1 truncate text-ink-3" :title="c.description">{{
          c.description
        }}</span>
        <Btn variant="ghost" @click="editing = { ...c }">Edit</Btn>
      </li>
    </ul>
  </Section>

  <Section title="Rules" note="Checked from top to bottom. The first match decides.">
    <template #action
      ><Btn :disabled="!mail.categories.length" @click="newRule"
        ><Plus aria-hidden="true" />New rule</Btn
      ></template
    >
    <ul v-if="rules.length" class="border-t border-line">
      <li
        v-for="r in rules"
        :key="r.id"
        class="flex min-h-12 items-center gap-3 border-b border-line px-1 py-2"
      >
        <Switch
          :label="`Rule for ${r.value}`"
          :model-value="r.enabled"
          @update:model-value="flip(r, $event)"
        />
        <button
          type="button"
          class="min-w-0 flex-1 truncate text-left hover:underline"
          :class="!r.enabled && 'text-ink-3'"
          @click="rule = { ...r }"
        >
          {{ FIELDS[r.field] }} {{ OPS[r.op] }} <span class="font-medium">{{ r.value }}</span>
        </button>
        <span class="flex shrink-0 items-center gap-2"
          ><Dot :color="mail.categoryById.get(r.categoryId)?.color ?? null" />{{
            mail.categoryById.get(r.categoryId)?.name
          }}</span
        >
        <IconBtn :icon="Trash2" label="Delete rule" @click="removeRule(r)" />
      </li>
    </ul>
    <p v-else class="border-y border-line py-3 text-ink-3">
      No rules yet. Changing a conversation's category can also create one for its sender.
    </p>
    <Btn class="mt-4" :loading="busy" @click="resort">Sort the inbox again</Btn>
  </Section>

  <Modal
    v-if="editing"
    :title="editing.id ? 'Edit category' : 'New category'"
    :busy="saving"
    @close="editing = null"
  >
    <form class="p-5 pt-4" @submit.prevent="saveCategory">
      <label for="cat-name" class="mb-1 block font-medium">Name</label>
      <input id="cat-name" v-model="editing.name" class="field" maxlength="40" required autofocus />
      <fieldset class="mt-4">
        <legend class="mb-1.5 font-medium">Colour</legend>
        <div class="flex gap-1.5">
          <label
            v-for="c in CATEGORY_COLORS"
            :key="c"
            class="grid size-8 cursor-pointer place-items-center rounded-md border border-transparent hover:bg-hover has-checked:border-accent has-checked:bg-accent-soft has-focus-visible:outline-2 has-focus-visible:outline-accent"
            :data-tip="c[0]!.toUpperCase() + c.slice(1)"
          >
            <input
              v-model="editing.color"
              type="radio"
              name="color"
              :value="c"
              class="sr-only"
              :aria-label="c"
            /><Dot :color="c" class="size-3.5!" />
          </label>
        </div>
      </fieldset>
      <label for="cat-about" class="mt-4 mb-1 block font-medium">What belongs here</label>
      <textarea
        id="cat-about"
        v-model="editing.description"
        class="field"
        rows="3"
        maxlength="300"
      />
      <p class="mt-1.5 text-ink-3">
        A plain sentence. AI reads it too when it sorts mail or suggests a category.
      </p>
      <div class="mt-5 flex gap-2">
        <Btn
          v-if="editing.id"
          variant="danger"
          :disabled="saving"
          @click="((removing = editing), (editing = null))"
          >Delete</Btn
        >
        <Btn class="ml-auto" :disabled="saving" @click="editing = null">Cancel</Btn
        ><Btn type="submit" variant="primary" :loading="saving" :disabled="!editing.name.trim()"
          >Save category</Btn
        >
      </div>
    </form>
  </Modal>

  <Modal
    v-if="rule"
    :title="rule.id ? 'Edit rule' : 'New rule'"
    width="34rem"
    :busy="saving"
    @close="rule = null"
  >
    <form class="p-5 pt-4" @submit.prevent="saveRule">
      <div class="grid grid-cols-[10rem_7.5rem_1fr] gap-2 max-sm:grid-cols-1">
        <select v-model="rule.field" class="field" aria-label="Part of the message">
          <option v-for="(text, key) in FIELDS" :key="key" :value="key">{{ text }}</option>
        </select>
        <select v-model="rule.op" class="field" aria-label="Comparison">
          <option v-for="(text, key) in OPS" :key="key" :value="key">{{ text }}</option>
        </select>
        <input
          v-model="rule.value"
          class="field"
          aria-label="Text to match"
          :placeholder="rule.field === 'senderDomain' ? 'example.com' : 'Text to match'"
          required
          spellcheck="false"
        />
      </div>
      <label for="rule-category" class="mt-4 mb-1 block font-medium">Sort into</label>
      <select id="rule-category" v-model="rule.categoryId" class="field">
        <option v-for="c in mail.categories" :key="c.id" :value="c.id">{{ c.name }}</option>
      </select>
      <div class="mt-5 flex justify-end gap-2">
        <Btn :disabled="saving" @click="rule = null">Cancel</Btn
        ><Btn type="submit" variant="primary" :loading="saving" :disabled="!rule.value.trim()"
          >Save rule</Btn
        >
      </div>
    </form>
  </Modal>

  <Modal
    v-if="removing"
    :title="`Delete ${removing.name}?`"
    :busy="saving"
    @close="removing = null"
  >
    <p class="px-5 pt-2 text-ink-2">
      Its rules are deleted too, and its conversations become unsorted. No mail is deleted.
    </p>
    <div class="flex justify-end gap-2 p-5">
      <Btn :disabled="saving" @click="removing = null">Keep</Btn
      ><Btn variant="danger" :loading="saving" @click="removeCategory">Delete category</Btn>
    </div>
  </Modal>
</template>
