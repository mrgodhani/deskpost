import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { useBackend } from '@/lib/api'
import type { AiProvider, AiProviderState, AiThreadTask } from '@/lib/types'
import { useAiRequest } from './airequest'
import { useSettings } from './settings'

/** The providers, and what is asked about the open conversation. */
export const useAi = defineStore('ai', () => {
  const providers = ref<AiProviderState[]>([])
  const threadId = ref<number | null>(null)
  const task = ref<AiThreadTask>('summarize')
  const instruction = ref('')
  const request = useAiRequest()

  const ready = computed(() => providers.value.filter((p) => p.ready))
  const active = computed(() => {
    const wanted = useSettings().values.defaultAiProvider
    return ready.value.find((p) => p.settings.provider === wanted) ?? ready.value[0] ?? null
  })
  const isOpen = computed(() => threadId.value !== null)

  async function load() {
    providers.value = await useBackend().aiProviders()
  }

  function open(id: number) {
    request.back()
    threadId.value = id
    instruction.value = ''
  }

  function close() {
    request.back()
    threadId.value = null
  }

  async function prepare(next: AiThreadTask, provider: AiProvider | null = null) {
    const id = threadId.value
    if (id === null) return
    task.value = next
    await request.prepare(() =>
      useBackend().prepareAi({
        task: next,
        threadId: id,
        instruction: next === 'draftReply' ? instruction.value.trim() || null : null,
        provider: provider ?? active.value?.settings.provider ?? null,
      }),
    )
  }

  return {
    providers,
    threadId,
    task,
    instruction,
    ready,
    active,
    isOpen,
    load,
    open,
    close,
    ...request,
    prepare,
  }
})
