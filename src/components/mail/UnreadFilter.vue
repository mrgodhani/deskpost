<script setup lang="ts">
import { ref } from 'vue'
import { useMail } from '@/stores/mail'

/** Whether the list shows all of its mail or only what is unread. */
defineProps<{ tight?: boolean }>()
const mail = useMail()
const root = ref<HTMLElement>()
const buttons = () => [...(root.value?.querySelectorAll('button') ?? [])]

defineExpose({
  /** Which of the two has the focus. */
  focused: () => {
    const at = buttons().findIndex((button) => button === document.activeElement)
    return at < 0 ? undefined : at
  },
  focus: (at: number) => buttons()[at]?.focus(),
})
</script>

<template>
  <div ref="root" class="ml-auto flex rounded-md bg-sunken p-0.5" role="group" aria-label="Show">
    <button
      v-for="o in [false, true]"
      :key="String(o)"
      type="button"
      :aria-pressed="mail.unreadOnly === o"
      class="h-6 rounded text-sm font-medium text-ink-3 hover:text-ink aria-pressed:bg-raised aria-pressed:text-ink aria-pressed:shadow-xs"
      :class="tight ? 'px-1.5' : 'px-2'"
      @click="mail.filter({ unread: o })"
    >
      {{ o ? 'Unread' : 'All' }}
    </button>
  </div>
</template>
