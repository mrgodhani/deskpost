import { defineStore } from 'pinia'
import { computed, ref } from 'vue'
import { toAppError, useBackend } from '@/lib/api'
import type { AiPreview, AiProvider, AiProviderState, AiResult, AiTask } from '@/lib/types'
import { useSettings } from './settings'

type Stage =
  | { name: 'choose' }
  | { name: 'preparing' }
  | { name: 'review'; preview: AiPreview }
  | { name: 'running'; preview: AiPreview }
  | { name: 'done'; preview: AiPreview; result: AiResult }
  | { name: 'failed'; message: string; retry: boolean }

/** Nothing is sent before the person has seen the review stage and pressed Send. */
export const useAi = defineStore('ai', () => {
  const providers = ref<AiProviderState[]>([])
  const threadId = ref<number | null>(null)
  const stage = ref<Stage>({ name: 'choose' })
  const task = ref<AiTask>('summarize')
  const instruction = ref('')
  let run = 0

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
    run++
    threadId.value = id
    stage.value = { name: 'choose' }
    instruction.value = ''
  }

  function close() {
    run++
    threadId.value = null
    stage.value = { name: 'choose' }
  }

  function back() {
    run++
    stage.value = { name: 'choose' }
  }

  async function prepare(next: AiTask, provider: AiProvider | null = null) {
    if (threadId.value === null) return
    const mine = ++run
    task.value = next
    stage.value = { name: 'preparing' }
    try {
      const preview = await useBackend().prepareAi({
        task: next,
        threadId: threadId.value,
        instruction: next === 'draftReply' ? instruction.value.trim() || null : null,
        provider: provider ?? active.value?.settings.provider ?? null,
      })
      if (mine === run) stage.value = { name: 'review', preview }
    } catch (error) {
      if (mine === run)
        stage.value = { name: 'failed', message: toAppError(error).message, retry: false }
    }
  }

  async function send() {
    if (stage.value.name !== 'review') return
    const { preview } = stage.value
    const mine = ++run
    stage.value = { name: 'running', preview }
    try {
      const result = await useBackend().runAi(preview.token)
      if (mine === run) stage.value = { name: 'done', preview, result }
    } catch (error) {
      const e = toAppError(error)
      if (mine === run) stage.value = { name: 'failed', message: e.message, retry: e.retryable }
    }
  }

  return {
    providers,
    threadId,
    stage,
    task,
    instruction,
    ready,
    active,
    isOpen,
    load,
    open,
    close,
    back,
    prepare,
    send,
  }
})
