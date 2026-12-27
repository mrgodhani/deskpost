import { describe, expect, it } from 'vitest'
import { createSampleBackend } from '@/lib/sample/backend'
import { FACTS, SAMPLE_THREADS } from '@/lib/sample/mail'

// facts.json is written by the app's own code (crates/ai/src/tests/sample.rs).
describe('the sample mailbox says what the app says', () => {
  it.each(FACTS.requests.map((r, i) => [i, r.task, r] as const))(
    'request %i, %s',
    async (_, task, expected) => {
      const api = createSampleBackend(expected.now)
      await api.saveSettings({ ...(await api.settings()), redactBeforeAi: expected.redact })
      await api.setAiKey('anthropic', 'made-up')
      const preview = await api.prepareAi({
        task,
        threadId: expected.thread + 1,
        instruction: expected.instruction,
        provider: 'anthropic',
      })
      expect(preview.payload).toBe(expected.payload)
      expect(preview.estimatedCostUsd).toBeCloseTo(expected.estimatedCostUsd!, 6)
      expect(preview).toMatchObject({
        messageCount: expected.messageCount,
        wordCount: expected.wordCount,
        redactedEmails: expected.redactedEmails,
        redactedPhones: expected.redactedPhones,
        estimatedInputTokens: expected.estimatedInputTokens,
      })
    },
  )

  it('names another model in the request, and does not guess its price', async () => {
    const api = createSampleBackend()
    await api.setAiKey('openai', 'made-up')
    const { settings } = (await api.aiProviders()).find((p) => p.settings.provider === 'openai')!
    await api.saveAiSettings({ ...settings, fastModel: 'another-model' })
    const preview = await api.prepareAi({
      task: 'summarize',
      threadId: 1,
      instruction: null,
      provider: 'openai',
    })
    expect(preview.payload).toContain('"model": "another-model"')
    expect(preview.estimatedCostUsd).toBeNull()
  })

  it('gives every sorted message its reason', async () => {
    const { items } = await createSampleBackend().threads({
      view: 'inbox',
      accountId: null,
      categoryId: null,
      search: null,
      unreadOnly: false,
      cursor: null,
      limit: 50,
    })
    const unsorted = items.filter((t) => !t.categoryId)
    expect(unsorted.map((t) => t.subject)).toEqual(['Could you quote for a second phase?'])
    for (const t of items) expect(!!t.reason?.text).toBe(!!t.categoryId)
    expect(FACTS.sorted).toHaveLength(SAMPLE_THREADS.length)
  })
})
