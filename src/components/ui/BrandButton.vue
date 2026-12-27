<script setup lang="ts">
defineProps<{ brand: 'google' | 'microsoft'; type?: 'button' | 'submit'; disabled?: boolean }>()
</script>

<template>
  <button :type="type ?? 'button'" :disabled="disabled">
    Sign in with {{ brand === 'google' ? 'Google' : 'Microsoft' }}
  </button>
</template>
