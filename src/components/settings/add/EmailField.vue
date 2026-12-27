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

const address = computed(() => addressIn(email.value))
const problem = computed(() => {
  if (!address.value) return 'Enter a full address, such as name@example.com'
  return mail.isConnected(address.value) ? `${address.value} is already connected.` : ''
})

/** The address to go on with. Without one, the field says why and takes the focus. */
function check(): string | null {
  asked.value = true
  if (!problem.value) return (email.value = address.value!)
  input.value?.focus()
  return null
}
defineExpose({ check })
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
      :aria-invalid="asked && !!problem"
      :aria-describedby="`${id}-problem ${id}-hint`"
    />
    <!-- There from the start, because a region that arrives already filled is often not read out. -->
    <div :id="`${id}-problem`" role="alert">
      <p v-if="asked && problem" class="mt-1 text-sm wrap-anywhere text-danger">{{ problem }}</p>
    </div>
    <p v-if="hint" :id="`${id}-hint`" class="mt-1.5 text-ink-3">{{ hint }}</p>
  </div>
</template>
