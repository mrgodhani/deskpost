import type { AiPreview, AiTask, Category, Message } from '../types'
import { FACTS, type ProviderFacts } from './mail'

/**
 * Writes the request the app would send about a sample message, in the browser. The app does this in
 * crates/ai/src/prompt.rs; the tests hold the two to the same text. This one leaves out what the
 * sample mail never needs: shortening long conversations, unusual addresses, and hiding card numbers
 * and other details that the app never sends.
 */

const OWNER = 'Sam Okafor'
const EMAIL = /[\w.+-]*\w@(?:[\w-]+\.)+\w+/g
const PHONE = /\+\d(?: ?\d){7,14}/g

interface Asked {
  facts: ProviderFacts
  model: string
  task: AiTask
  instruction: string | null
  messages: Message[]
  categories: Category[]
  redact: boolean
  now: number
}

type Request = Pick<
  AiPreview,
  'messageCount' | 'wordCount' | 'hidden' | 'payload' | 'estimatedInputTokens' | 'estimatedCostUsd'
>

/** For example "Thu 24 Dec 2026 10:15 UTC". */
function formatDate(millis: number): string {
  const [weekday, day, month, year, time] = new Date(millis).toUTCString().split(/,? /)
  return `${weekday} ${Number(day)} ${month} ${year} ${time!.slice(0, 5)} UTC`
}

const prefixed = (text: string, prefix: string) =>
  text
    .split('\n')
    .map((line) => `${prefix}${line}`.trimEnd() + '\n')
    .join('')

/** About four ASCII characters for each token, and one token for any other character. */
function estimateTokens(text: string): number {
  const other = [...text].filter((c) => c.charCodeAt(0) > 127).length
  return Math.ceil(([...text].length - other) / 4) + other
}

export function buildRequest(asked: Asked): Request {
  const { facts, model, task, redact, categories } = asked
  const seen = { email: new Map<string, number>(), phone: new Map<string, number>() }
  const place = (kind: 'email' | 'phone', value: string) => {
    const key = kind === 'email' ? value.toLowerCase() : value.replace(/\D/g, '')
    if (!seen[kind].has(key)) seen[kind].set(key, seen[kind].size + 1)
    return `[${kind} ${seen[kind].get(key)}]`
  }
  const hide = (text: string) =>
    redact
      ? text.replace(EMAIL, (m) => place('email', m)).replace(PHONE, (m) => place('phone', m))
      : text
  const messages = [...asked.messages].sort((a, b) => a.date - b.date || a.id - b.id)
  for (const m of messages) for (const a of [m.from, ...m.to, ...m.cc]) hide(a.email)

  const people = (all: Message['to']) =>
    all.map((a) => (a.name ? `${hide(a.name)} <${hide(a.email)}>` : hide(a.email))).join(', ')
  // The newest message first, so that its details get the first numbers, as in the app.
  const blocks = messages
    .map((m, i) => ({ m, i }))
    .reverse()
    .map(({ m, i }) => {
      const files = m.attachments.filter((a) => !a.inline).map((a) => hide(a.filename))
      const header = [
        `Message ${i + 1} of ${messages.length}`,
        `From: ${people([m.from])}`,
        `To: ${people(m.to)}`,
        ...(m.cc.length ? [`Cc: ${people(m.cc)}`] : []),
        `Date: ${formatDate(m.date)}`,
        `Subject: ${hide(m.subject)}`,
        ...(files.length ? [`Attached files, names only: ${files.join(', ')}`] : []),
      ].join('\n')
      const text = hide(m.text.trim()) || '(No text in this message.)'
      return { text, block: prefixed(header, '| ') + prefixed(text, '|    ') }
    })
    .reverse()

  let input = ''
  if (task === 'categorize') {
    input += "The user's categories:\n"
    categories.forEach((c, i) => {
      input += `c${i + 1}: ${hide(c.name)}${c.description ? `. ${hide(c.description)}` : ''}\n`
    })
  } else {
    input += `The user's name: ${OWNER}\nToday's date: ${formatDate(asked.now)}\n`
  }
  if (task === 'draftReply') {
    const instruction = hide(asked.instruction?.trim() ?? '')
    input += instruction
      ? `\nThe user's instruction for this reply:\n${prefixed(instruction, '> ')}`
      : '\nThe user gave no special instruction for this reply.\n'
  }
  const last = {
    summarize: 'Now summarise the email data above for the user.',
    draftReply: "Now write the user's reply to the newest message above.",
    categorize: 'Now choose the category for the email data above.',
  }[task]
  input += `\n=== EMAIL DATA START ===\n${blocks.map((b) => b.block).join('|\n')}=== EMAIL DATA END ===\n\n${last}`

  const instructions = FACTS.instructions[task]
  const standard = task === 'draftReply' ? facts.writingModel : facts.fastModel
  const settings = facts.settings[task].replace(
    `"model": ${JSON.stringify(standard)}`,
    () => `"model": ${JSON.stringify(model)}`,
  )
  const estimatedInputTokens = estimateTokens(instructions) + estimateTokens(input)
  const { fixed, perMillion } = facts.cost[task]
  return {
    messageCount: messages.length,
    wordCount: blocks.reduce((n, b) => n + b.text.split(/\s+/).filter(Boolean).length, 0),
    hidden: (['email', 'phone'] as const)
      .map((kind) => ({ kind, count: seen[kind].size }))
      .filter((h) => h.count),
    payload: `INSTRUCTIONS TO THE MODEL\n\n${instructions}\n\nREQUEST AND EMAIL\n\n${input}\n\nSETTINGS SENT WITH THE REQUEST\n\n${settings}\n\nYour ${facts.name} key is sent too, in a request header.\n`,
    estimatedInputTokens,
    // The price of another model is not known here.
    estimatedCostUsd:
      model === standard ? fixed + (estimatedInputTokens * perMillion) / 1_000_000 : null,
  }
}
