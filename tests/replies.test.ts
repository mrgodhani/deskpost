import { describe, expect, it } from 'vitest'
import { createSampleBackend } from '@/lib/sample/backend'
import { reply } from '@/lib/sample/reply'
import recorded from '@/lib/sample/replies.json'
import type { Message, ReplyKind } from '@/lib/types'

/**
 * src/lib/sample/replies.json holds what the composer made of a reply while the rule for it was
 * the composer's own. The rule is now in Rust, and crates/core/tests/reply.rs holds it to this
 * file. The sample mailbox has no Rust, so its stand-in is held to the same file here. The file is
 * the reference for both: never edit it, and never to make a change pass.
 */
const accounts = new Map(recorded.accounts.map((a) => [a.id, a]))
const blank = { id: 1, threadId: 1, date: 0, text: '', hasHtml: false, unread: false }
const message = (fields: (typeof recorded.cases)[number]['message']): Message => ({
  ...blank,
  ...fields,
  attachments: [],
  canUnsubscribe: false,
})

describe('a reply in the sample mailbox', () => {
  it('is what the composer made of it, in every recorded case', () => {
    expect(recorded.cases.length).toBe(172)
    for (const c of recorded.cases) {
      const made = reply(accounts.get(c.account)!, message(c.message), c.kind as ReplyKind, c.body)
      expect(made, `${c.name} (${c.kind})`).toEqual(c.gives)
    }
  })
  it('is answered by the sample backend for each message of the sample mailbox', async () => {
    const api = createSampleBackend(0)
    const sample = recorded.cases.filter((c) => c.messageId !== null)
    expect(sample.length).toBe(40)
    const messages = new Map<number, Message>()
    for (let id = 1; messages.size < sample.length / 2; id++)
      for (const m of (await api.thread(id)).messages) messages.set(m.id, m)
    for (const c of sample) {
      const made = await api.reply(messages.get(c.messageId!)!, c.kind as ReplyKind, c.body)
      expect(made, `${c.name} (${c.kind})`).toEqual(c.gives)
    }
  })
})
