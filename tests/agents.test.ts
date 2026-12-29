import { describe, expect, it } from 'vitest'
import type { Backend, BackendEvents } from '@/lib/api'
import { createSampleBackend } from '@/lib/sample/backend'
import type { Draft } from '@/lib/types'
import { useMail } from '@/stores/mail'
import { region, settle, start, text } from './helpers'

/** The app on the sample mailbox, and a way to say what Rust says in the background. */
async function listening(replace: Partial<Backend> = {}) {
  const sample = createSampleBackend()
  const handlers = new Map<string, (payload: never) => void>()
  const { api } = await start({
    ...sample,
    on: async (event, handler) => {
      handlers.set(event, handler as never)
      return sample.on(event, handler)
    },
    ...replace,
  })
  const tell = async <K extends keyof BackendEvents>(event: K, payload: BackendEvents[K]) => {
    handlers.get(event)?.(payload as never)
    await settle()
  }
  return { api, sample, tell }
}

/** A draft as an agent's tool leaves it in the store. */
const fromAgent = (id: number, subject: string): Draft => ({
  id,
  accountId: 'work',
  to: [{ name: 'Dana Whitlock', email: 'dana@northlight.example' }],
  cc: [],
  bcc: [],
  subject,
  body: 'Hi Dana,\n\nTomorrow is fine.\n\nSam Okafor\nOkafor Design',
  sourceMessageId: null,
  kind: 'new',
  attachments: [],
  updatedAt: Date.now(),
  writtenBy: 'Claude Code',
})

describe('a draft an agent wrote', () => {
  it('is in the list without a restart', async () => {
    const stored: Draft[] = []
    const { sample, tell } = await listening({
      drafts: async () => [...stored, ...(await sample.drafts())],
    })
    useMail().go('drafts')
    await settle()
    expect(text()).not.toContain('Returns page')

    stored.push(fromAgent(950, 'Returns page'))
    await tell('drafts-changed', null)
    expect(region('Drafts').textContent).toContain('Returns page')
  })
})
