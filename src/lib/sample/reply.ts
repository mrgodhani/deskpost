import type { Account, Address, Message, Reply, ReplyKind } from '../types'

/**
 * Works out what a reply starts with, in the browser. The app does this in
 * crates/core/src/reply.rs. replies.json holds what the composer made of 172 cases while the rule
 * was its own, and the tests hold both this and the app to that file. Never edit it by hand.
 */

const unique = (list: Address[], except: Set<string>) => {
  const seen = new Set(except)
  return list.filter((a) => {
    const key = a.email.toLowerCase()
    return seen.has(key) ? false : seen.add(key)
  })
}

/** AI drafts sign off with the person's name. The signature replaces that, not repeats it. */
const signed = (body: string, signature: string) => {
  const text = signature.trim()
  const sign = text ? `\n\n${text}` : ''
  if (!sign || !body) return body + sign
  const lines = body.trimEnd().split('\n')
  const last = lines.at(-1)!.trim().toLowerCase()
  const name = text.split('\n')[0]!.trim().toLowerCase()
  if (last && (last === name || last === name.split(/\s+/)[0])) lines.pop()
  return lines.join('\n').trimEnd() + sign
}

export function reply(
  account: Pick<Account, 'email' | 'signature'>,
  source: Message,
  kind: ReplyKind,
  body: string,
): Reply {
  const me = account.email.toLowerCase()
  const isMe = (address: Address) => address.email.toLowerCase() === me
  const own = isMe(source.from)
  // Answering your own message writes to the same people again. A form on your website also
  // writes from your address, but only to you, and names the visitor as the one to answer.
  const form = source.to.every(isMe) && source.replyTo.some((a) => !isMe(a))
  const to = own && !form ? source.to : source.replyTo.length ? source.replyTo : [source.from]
  const taken = new Set([me, ...to.map((a) => a.email.toLowerCase())])
  return {
    to: unique(to, new Set()),
    cc: kind === 'replyAll' ? unique([...(own ? [] : source.to), ...source.cc], taken) : [],
    subject: /^\s*re\s*:/i.test(source.subject) ? source.subject : `Re: ${source.subject}`,
    body: signed(body, account.signature),
  }
}
