<script setup lang="ts">
import { computed, ref, useId } from 'vue'
import { addressIn } from '@/lib/format'
import { useMail } from '@/stores/mail'

defineProps<{ hint?: string }>()
const email = defineModel<string>({ required: true })
const mail = useMail()
const id = useId()
const input = ref<HTMLInputElement>()
/** Nothing is called wrong before the person has asked to go on. */
const asked = ref(false)
/** Why an address was not accepted. It says nothing about the next one. */
const refused = ref<{ address: string; message: string } | null>(null)

const address = computed(() => addressIn(email.value))
const refusal = computed(() =>
  refused.value?.address === address.value ? refused.value.message : '',
)
const problem = computed(() => {
  if (!address.value) return 'Enter a full address, such as name@example.com'
  if (mail.isConnected(address.value)) return `${address.value} is already connected.`
  return refusal.value
})
/** A refusal is an answer, so it does not wait for the person to go on. */
const shown = computed(() => (asked.value || refusal.value ? problem.value : ''))

/** The address to go on with. Without one, the field says why and takes the focus. */
function check(): string | null {
  asked.value = true
  // It is asked again, and the answer can be another one.
  refused.value = null
  if (!problem.value) return (email.value = address.value!)
  input.value?.focus()
  return null
}
/** Says why the app cannot go on with an address, in the same way. */
function refuse(address: string, message: string) {
  refused.value = { address, message }
}
defineExpose({ check, refuse, focus: () => input.value?.focus() })
</script>

<template>
  <div>
    <label :for="id" class="mb-1 block font-medium">Email address</label>
    <input
      :id="id"
      ref="input"
      v-model="email"
      type="email"
      class="field"
      autocomplete="email"
      spellcheck="false"
      :aria-invalid="!!shown"
      :aria-describedby="`${id}-problem ${id}-hint`"
    />
    <!-- There from the start, because a region that arrives already filled is often not read out. -->
    <div :id="`${id}-problem`" role="alert">
      <p v-if="shown" class="mt-1 text-sm wrap-anywhere text-danger">{{ shown }}</p>
    </div>
    <p v-if="hint" :id="`${id}-hint`" class="mt-1.5 text-ink-3">{{ hint }}</p>
  </div>
</template>
