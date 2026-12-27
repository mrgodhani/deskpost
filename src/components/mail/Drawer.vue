<script setup lang="ts">
import { onBeforeUnmount, onMounted, ref, watch } from 'vue'
import { restoreFocus } from '@/lib/focus'
import { useCompose } from '@/stores/compose'
import { useMail } from '@/stores/mail'
import { useUi } from '@/stores/ui'
import Sidebar from './Sidebar.vue'

/**
 * The sidebar over the mail. It is not a `dialog`, whose top layer would hide the
 * account menu; App makes everything behind it inert instead.
 */
const mail = useMail()
const compose = useCompose()
const ui = useUi()
const box = ref<HTMLElement>()
const opener = document.activeElement
const close = () => (ui.drawer = false)

/** Choosing anything in it is the end of it. */
watch(
  () => [mail.place, mail.categoryId, mail.accountId, ui.screen, ui.palette, compose.draft],
  close,
)
onMounted(() => box.value?.querySelector<HTMLElement>('button')?.focus())
onBeforeUnmount(() => setTimeout(() => restoreFocus(opener)))
</script>

<template>
  <div
    ref="box"
    class="fixed inset-0 z-40 flex"
    role="dialog"
    aria-label="Mailboxes"
    aria-modal="true"
    style="--sidebar-width: 232px"
    @keydown.esc.stop="close"
    @click="
      ($event.target as Element).closest('#sidebar button[aria-current], #sidebar li button') &&
      close()
    "
  >
    <Sidebar class="pop-in shadow-pop" />
    <div class="flex-1 bg-black/35" @click="close" />
  </div>
</template>
