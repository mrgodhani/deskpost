<script setup lang="ts">
import { useId } from 'vue'

const name = defineModel<string>({ required: true })
const id = useId()
</script>

<template>
  <div>
    <label :for="id" class="mb-1 block font-medium"
      >Your name <span class="font-normal text-ink-3">(optional)</span></label
    >
    <input
      :id="id"
      v-model="name"
      class="field"
      autocomplete="name"
      placeholder="Shown on messages you send"
    />
  </div>
</template>
