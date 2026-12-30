<script setup lang="ts">
import { X } from '@lucide/vue'
import { onMounted, onUnmounted, ref, useId } from 'vue'
import { useUi } from '@/stores/ui'
import IconBtn from './IconBtn.vue'

const props = withDefaults(defineProps<{ title: string; width?: string; hideTitle?: boolean }>(), {
  width: '28rem',
})
const emit = defineEmits<{ close: [] }>()
const ui = useUi()
const dialog = ref<HTMLDialogElement>()
const id = useId()
let opener: Element | null = null

onMounted(() => {
  opener = document.activeElement
  dialog.value?.showModal()
})
// Only once it is gone, which also closes it. In Chromium a dialog that is removed after it gave
// the focus back takes the caret along, and the field then takes no typing.
onUnmounted(() => {
  if (opener instanceof HTMLElement && opener.isConnected) opener.focus()
})
</script>

<!-- A modal dialog takes input even inside something inert, so it has to be inert itself. -->
<template>
  <dialog
    ref="dialog"
    :aria-labelledby="id"
    :inert="ui.blocked"
    class="slide-up m-auto max-h-[86vh] outline-none w-[calc(100vw-3rem)] overflow-hidden rounded-xl border border-line bg-raised p-0 text-ink shadow-pop backdrop:bg-black/35"
    :style="{ maxWidth: props.width }"
    @cancel.prevent="emit('close')"
    @click.self="emit('close')"
    @keydown.stop
  >
    <div class="flex max-h-[86vh] flex-col">
      <h2 v-if="hideTitle" :id="id" class="sr-only">{{ title }}</h2>
      <header v-else class="flex shrink-0 items-center gap-3 pt-4 pr-3 pl-5">
        <h2 :id="id" class="min-w-0 flex-1 text-lg font-semibold [overflow-wrap:anywhere]">
          {{ title }}
        </h2>
        <IconBtn :icon="X" label="Close" @click="emit('close')" />
      </header>
      <slot />
    </div>
  </dialog>
</template>
