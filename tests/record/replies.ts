/**
 * Records what the composer makes of a reply, into src/lib/sample/replies.json: who it goes to,
 * its Cc, its subject and its body with the signature. The rule in Rust (crates/core/src/reply.rs)
 * must give the same for every case, so the file is that rule's reference. Never edit it by hand.
 *
 * It runs the real rule in src/stores/compose.ts, for a reply and a reply to all of every message
 * of the sample mailbox, and for the written cases below. Record again with
 *
 *   pnpm vitest run --config tests/record/vitest.config.ts
 *
 * and read the diff.
 */
import { writeFileSync } from 'node:fs'
import { resolve } from 'node:path'
import { createPinia, setActivePinia } from 'pinia'
import { expect, test } from 'vitest'
import { setBackend, type Backend } from '@/lib/api'
import { createSampleBackend } from '@/lib/sample/backend'
import { SAMPLE_THREADS } from '@/lib/sample/mail'
import type { Account, Address, Message, ThreadDetail } from '@/lib/types'
import { useCompose } from '@/stores/compose'
import { useMail } from '@/stores/mail'

type Kind = 'reply' | 'replyAll'

interface Written {
  name: string
  account: string
  from: Address
  replyTo?: Address[]
  to: Address[]
  cc?: Address[]
  subject?: string
  body?: string
}

/** Accounts the sample mailbox lacks: without a signature, and with one that needs tidying. */
const EXTRA = [
  { id: 'plain', email: 'Kim.Baum@Postbox.example', signature: '' },
  { id: 'blank', email: 'kim@baum.example', signature: ' \n\t' },
  {
    id: 'titled',
    email: 'elodie@durand.example',
    signature: '\n  Dr.  Élodie Durand \nLabor Nord\n',
  },
]

const sam: Address = { name: 'Sam Okafor', email: 'sam@okafor.example' }
const home: Address = { name: 'Sam Okafor', email: 'sam.okafor@postbox.example' }
const kim: Address = { name: 'Kim Baum', email: 'kim.baum@postbox.example' }
const elodie: Address = { name: 'Élodie Durand', email: 'elodie@durand.example' }
const amara: Address = { name: 'Amara Osei', email: 'amara@fernhouse.example' }
const jonas: Address = { name: 'Jonas Weil', email: 'jonas@weilundpartner.example' }
const priya: Address = { name: null, email: 'priya@nairlegal.example' }
const visitor: Address = { name: 'Noor Haddad', email: 'noor@haddad.example' }
const list: Address = { name: 'Studio list', email: 'studio@lists.example' }

const subjects = [
  'Re: Phase two',
  'RE: Phase two',
  're:Phase two',
  ' \tRe : Phase two',
  '\u00a0Re: Phase two',
  'Re Phase two',
  'Regarding phase two',
  'AW: Phase two',
  'Fwd: Phase two',
  'Re',
  '',
  // White space for JavaScript, not for every language, and the other way round.
  '\ufeffRe\u2003: Phase two',
  '\u0085Re: Phase two',
]

/** What a person writes above the signature, and what an AI draft ends in. */
const bodies = [
  'Hello Amara,\n\nTuesday works.',
  'Hello Amara,\n\nTuesday works.\n\nBest,\nSam Okafor',
  'Hello Amara,\n\nTuesday works.\n\nBest,\nSam',
  'Hello Amara,\n\nTuesday works.\n\nBest,\n  sam OKAFOR  \n\n',
  'Hello Amara,\r\n\r\nTuesday works.\r\n\r\nBest,\r\nSam Okafor\r\n',
  'Hello Amara,\n\nTuesday works.\n\nBest,\nSamuel',
  'Hello Amara,\n\nTuesday works.\n\nBest, Sam',
  'Tuesday works.\n\nSam Okafor\nOkafor Design',
  'Sam',
  'Sam Okafor\n',
  '\n\nSam',
  '  \n',
  'Tuesday works.  \n\n',
  'Best,\n\u00a0Sam\ufeff\n',
  'Best,\nSam\u0085',
]

const WRITTEN: Written[] = [
  // Your own message.
  {
    name: 'your own message goes to the same people again',
    account: 'work',
    from: sam,
    to: [amara, jonas],
    cc: [priya],
  },
  {
    name: 'your own message that also went to you',
    account: 'work',
    from: sam,
    to: [sam, amara],
    cc: [sam, jonas],
  },
  { name: 'your own note to yourself', account: 'work', from: sam, to: [sam] },
  {
    name: 'your own note to yourself, with others in Cc',
    account: 'work',
    from: sam,
    to: [sam],
    cc: [amara, sam],
  },
  {
    name: 'your own message that names you as the one to answer',
    account: 'work',
    from: sam,
    replyTo: [sam],
    to: [sam],
  },
  {
    name: 'your own message to others that names someone to answer',
    account: 'work',
    from: sam,
    replyTo: [jonas],
    to: [amara],
    cc: [jonas, priya],
  },
  { name: 'your own message with no one in To', account: 'work', from: sam, to: [], cc: [amara] },
  {
    name: 'your own message with no one in To that names someone to answer',
    account: 'work',
    from: sam,
    replyTo: [jonas],
    to: [],
    cc: [amara],
  },
  {
    name: 'your own message, with your address written in capitals',
    account: 'work',
    from: { name: null, email: 'SAM@Okafor.Example' },
    to: [amara],
    cc: [{ name: 'Sam', email: 'Sam@okafor.example' }],
  },
  {
    name: 'your own message from the other account is not yours here',
    account: 'work',
    from: home,
    to: [sam, amara],
  },
  {
    name: 'your own message in an account whose address has capitals',
    account: 'plain',
    from: kim,
    to: [amara, kim],
    cc: [jonas],
  },
  // The form on your website.
  {
    name: 'the website form names the visitor',
    account: 'work',
    from: { name: 'Okafor Design website', email: 'sam@okafor.example' },
    replyTo: [visitor],
    to: [sam],
  },
  {
    name: 'the website form with a copy to someone',
    account: 'work',
    from: sam,
    replyTo: [visitor],
    to: [sam],
    cc: [jonas, visitor, sam],
  },
  {
    name: 'the website form that names you and the visitor',
    account: 'work',
    from: sam,
    replyTo: [sam, visitor],
    to: [{ name: null, email: 'SAM@OKAFOR.EXAMPLE' }],
  },
  // Someone else's message.
  {
    name: 'a message to you and others',
    account: 'work',
    from: amara,
    to: [sam, jonas],
    cc: [priya, sam],
  },
  {
    name: 'a message that names someone else to answer',
    account: 'work',
    from: amara,
    replyTo: [jonas],
    to: [sam, priya],
    cc: [amara],
  },
  {
    name: 'a mailing list that takes the answers',
    account: 'work',
    from: amara,
    replyTo: [list],
    to: [list],
    cc: [sam],
  },
  {
    name: 'a message that names you as the one to answer',
    account: 'work',
    from: amara,
    replyTo: [sam],
    to: [sam, jonas],
  },
  {
    name: 'a message that names the same person twice',
    account: 'work',
    from: amara,
    replyTo: [jonas, { name: 'J. Weil', email: 'JONAS@weilundpartner.example' }, priya],
    to: [sam],
    cc: [priya],
  },
  {
    name: 'a message with the same people in To and Cc',
    account: 'work',
    from: amara,
    to: [jonas, sam, { name: null, email: 'Jonas@WeilUndPartner.example' }, amara],
    cc: [jonas, priya, priya],
  },
  {
    name: 'a message with you only in Bcc',
    account: 'work',
    from: amara,
    to: [jonas],
    cc: [priya],
  },
  { name: 'a message with no one in To', account: 'work', from: priya, to: [] },
  {
    name: 'a message to the other account',
    account: 'home',
    from: amara,
    to: [home, sam],
    cc: [jonas],
  },
  // The subject.
  ...subjects.map((subject): Written => ({
    name: `the subject ${JSON.stringify(subject)}`,
    account: 'work',
    from: amara,
    to: [sam],
    subject,
  })),
  // The body and the signature.
  ...bodies.map((body): Written => ({
    name: `the body ${JSON.stringify(body)}`,
    account: 'work',
    from: amara,
    to: [sam],
    body,
  })),
  ...['Thanks,\nSam', 'Thanks,\nSam Okafor', 'Thanks,\nSAM\n', 'Sam'].map((body): Written => ({
    name: `a one-word signature after ${JSON.stringify(body)}`,
    account: 'home',
    from: amara,
    to: [home],
    body,
  })),
  ...['', 'Thanks,\nKim', 'Thanks,\nKim  \n\n'].map((body): Written => ({
    name: `no signature after ${JSON.stringify(body)}`,
    account: 'plain',
    from: amara,
    to: [kim],
    body,
  })),
  ...['', 'Thanks,\nKim  \n'].map((body): Written => ({
    name: `a signature of spaces after ${JSON.stringify(body)}`,
    account: 'blank',
    from: amara,
    to: [{ name: null, email: 'kim@baum.example' }],
    body,
  })),
  ...[
    '',
    'Merci,\nDr. Élodie Durand',
    'Merci,\nDR.  ÉLODIE DURAND',
    'Merci,\nDr.',
    'Merci,\nÉlodie',
    'Merci,\nDr.  Élodie Durand\nLabor Nord',
  ].map((body): Written => ({
    name: `a signature to tidy after ${JSON.stringify(body)}`,
    account: 'titled',
    from: amara,
    to: [elodie],
    body,
  })),
]

test('records what the composer makes of a reply', async () => {
  const sample = createSampleBackend(0)
  const accounts: Account[] = await sample.accounts()
  const template = accounts[0]!
  for (const extra of EXTRA) accounts.push({ ...template, ...extra, username: extra.email })
  const first = await sample.thread(1)

  /** Written cases are conversations of one message, numbered after the sample mailbox. */
  const written = new Map<number, ThreadDetail>()
  WRITTEN.forEach((w, i) => {
    const id = 10_000 + i
    const message: Message = {
      ...first.messages[0]!,
      id,
      threadId: id,
      from: w.from,
      replyTo: w.replyTo ?? [],
      to: w.to,
      cc: w.cc ?? [],
      subject: w.subject ?? 'Phase two',
    }
    written.set(id, {
      summary: { ...first.summary, id, accountId: w.account, subject: message.subject },
      messages: [message],
    })
  })
  const api: Backend = {
    ...sample,
    accounts: async () => accounts,
    thread: async (id) => written.get(id) ?? sample.thread(id),
  }
  setBackend(api)
  setActivePinia(createPinia())
  const mail = useMail()
  const compose = useCompose()
  await mail.loadBasics()

  const cases: unknown[] = []
  const record = async (name: string, threadId: number, sampleMail: boolean, body: string) => {
    await mail.open(threadId)
    const detail = mail.detail!
    expect(detail.summary.id).toBe(threadId)
    for (const [i, message] of detail.messages.entries())
      for (const kind of ['reply', 'replyAll'] satisfies Kind[]) {
        expect(await compose.respond(kind, message, body)).toBe(true)
        const { to, cc, subject, body: text, accountId, sourceMessageId } = compose.draft!
        expect(sourceMessageId).toBe(message.id)
        cases.push({
          name: sampleMail ? `${name}, message ${i + 1}` : name,
          // Only mail of the sample mailbox has an id that means something.
          messageId: sampleMail ? message.id : null,
          account: accountId,
          kind,
          body,
          message: {
            from: message.from,
            replyTo: message.replyTo,
            to: message.to,
            cc: message.cc,
            subject: message.subject,
          },
          gives: { to, cc, subject, body: text },
        })
        // Not saved: the next one would otherwise have to make room for it.
        compose.draft = null
      }
  }
  for (const [index, thread] of SAMPLE_THREADS.entries())
    await record(`sample conversation ${index + 1}, "${thread.subject}"`, index + 1, true, '')
  for (const [id, detail] of written) {
    const w = WRITTEN[id - 10_000]!
    expect(detail.messages).toHaveLength(1)
    await record(w.name, id, false, w.body ?? '')
  }

  const file = {
    accounts: accounts.map(({ id, email, signature }) => ({ id, email, signature })),
    cases,
  }
  const path = resolve('src/lib/sample/replies.json')
  writeFileSync(path, JSON.stringify(file, null, 2) + '\n')
})
