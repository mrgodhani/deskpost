<script setup lang="ts">
import { ChevronDown } from '@lucide/vue'
import { ref, useId } from 'vue'

/** Details that few people need, behind a line that names them. It opens in place. */
const props = defineProps<{ title: string; startOpen?: boolean }>()
const open = ref(props.startOpen)
const id = useId()
</script>

<template>
  <div>
    <h3>
      <button
        type="button"
        class="inline-flex items-center gap-1.5 rounded-sm py-0.5 text-left font-medium text-ink-2 hover:text-ink"
        :aria-expanded="open"
        :aria-controls="open ? id : undefined"
        @click="open = !open"
      >
        {{ title
        }}<ChevronDown
          class="size-4 shrink-0 text-ink-3 transition-transform"
          :class="open && 'rotate-180'"
          aria-hidden="true"
        />
      </button>
    </h3>
    <div v-if="open" :id="id" class="mt-1.5"><slot /></div>
  </div>
</template>
