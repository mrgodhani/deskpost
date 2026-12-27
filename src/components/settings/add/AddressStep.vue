<script setup lang="ts">
import { ref } from 'vue'
import Btn from '../../ui/Btn.vue'
import EmailField from './EmailField.vue'

defineProps<{ busy: boolean; large?: boolean }>()
const emit = defineEmits<{ next: [address: string]; choose: [] }>()
const email = defineModel<string>('email', { required: true })
const field = ref<InstanceType<typeof EmailField>>()

function next() {
  const address = field.value?.check()
  if (address) emit('next', address)
}
function refuse(address: string, message: string) {
  field.value?.refuse(address, message)
  field.value?.focus()
}
defineExpose({ refuse })
</script>

<template>
  <form class="max-w-md" novalidate @submit.prevent="next">
    <EmailField
      ref="field"
      v-model="email"
      hint="Used on this computer to find your provider's settings."
    />
    <div class="mt-5 flex flex-wrap gap-2">
      <Btn type="submit" variant="primary" :loading="busy" :class="large && 'h-9! px-4!'"
        >Continue</Btn
      >
      <Btn variant="ghost" :class="large && 'h-9! px-4!'" @click="emit('choose')"
        >Choose a provider</Btn
      >
    </div>
  </form>
</template>
