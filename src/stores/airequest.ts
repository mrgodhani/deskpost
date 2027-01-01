import { computed, ref } from 'vue'
import { toAppError, useBackend } from '@/lib/api'
import type { AiPreview, AiResult } from '@/lib/types'

export type AiStage =
  | { name: 'choose' }
  | { name: 'preparing' }
  | { name: 'review'; preview: AiPreview }
  | { name: 'running'; preview: AiPreview }
  | { name: 'done'; preview: AiPreview; result: AiResult }
  | { name: 'failed'; message: string; retry: boolean }

/**
 * One request to AI, from the question to the answer. Nothing is sent before the person has seen
 * the review stage and pressed Send. An answer that comes after `back` is ignored.
 */
export function useAiRequest() {
  const stage = ref<AiStage>({ name: 'choose' })
  /** The request on screen or behind the answer. */
  const preview = computed(() => ('preview' in stage.value ? stage.value.preview : null))
  const asking = computed(() => stage.value.name === 'review' || stage.value.name === 'running')
  let run = 0
  let again = async () => {}

  function back() {
    run++
    stage.value = { name: 'choose' }
  }

  async function prepare(build: () => Promise<AiPreview>) {
    const mine = ++run
    again = () => prepare(build)
    stage.value = { name: 'preparing' }
    try {
      const preview = await build()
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

  /** Prepares the same question again, for the person to read and send. */
  const retry = () => again()

  return { stage, preview, asking, back, prepare, send, retry }
}
