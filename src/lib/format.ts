import type { Address, AiPreview } from './types'

const DAY = 86_400_000
const startOfDay = (ms: number) => new Date(ms).setHours(0, 0, 0, 0)

/** Today: time. This week: weekday. This year: day and month. Otherwise the full date. */
export function listDate(ms: number, now = Date.now()): string {
  const days = Math.round((startOfDay(now) - startOfDay(ms)) / DAY)
  const date = new Date(ms)
  if (days === 0) return date.toLocaleTimeString([], { hour: 'numeric', minute: '2-digit' })
  if (days === 1) return 'Yesterday'
  if (days > 1 && days < 7) return date.toLocaleDateString([], { weekday: 'short' })
  if (date.getFullYear() === new Date(now).getFullYear())
    return date.toLocaleDateString([], { day: 'numeric', month: 'short' })
  return date.toLocaleDateString([], { day: 'numeric', month: 'short', year: 'numeric' })
}

export function fullDate(ms: number): string {
  return new Date(ms).toLocaleString([], {
    weekday: 'short',
    day: 'numeric',
    month: 'short',
    year: 'numeric',
    hour: 'numeric',
    minute: '2-digit',
  })
}

/** Without the year, where that is clear. */
export const shortDate = (ms: number): string =>
  new Date(ms).toLocaleString([], {
    day: 'numeric',
    month: 'short',
    hour: 'numeric',
    minute: '2-digit',
  })

/** Ends a sentence. Some languages write a time as "5:50 p.m.", which then needs no second stop. */
export const sentence = (text: string): string => (text.endsWith('.') ? text : `${text}.`)

export function relative(ms: number, now = Date.now()): string {
  const minutes = Math.round((now - ms) / 60_000)
  if (minutes < 1) return 'just now'
  if (minutes < 60) return `${minutes} min ago`
  const hours = Math.round(minutes / 60)
  if (hours < 24) return `${hours} h ago`
  return listDate(ms, now)
}

export const personName = (a: Address): string => a.name?.trim() || a.email

export function participants(list: Address[]): string {
  if (list.length === 0) return 'No sender'
  if (list.length === 1) return personName(list[0]!)
  const first = list.map((a) => personName(a).split(/\s+/)[0]!)
  return first.length > 3
    ? `${first.slice(0, 2).join(', ')} +${first.length - 2}`
    : first.join(', ')
}

export function initials(a: Address): string {
  const words = personName(a)
    .replace(/[^\p{L}\p{N}\s]/gu, ' ')
    .trim()
    .split(/\s+/)
    .filter(Boolean)
  const letters = words.length > 1 ? [words[0]!, words.at(-1)!] : words
  return letters.map((w) => [...w][0]!.toUpperCase()).join('') || '?'
}

export function fileSize(bytes: number): string {
  if (bytes < 1024) return `${bytes} B`
  const units = ['KB', 'MB', 'GB']
  let value = bytes / 1024
  let unit = 0
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024
    unit++
  }
  return `${value >= 10 ? Math.round(value) : value.toFixed(1)} ${units[unit]}`
}

export function cost(usd: AiPreview['estimatedCostUsd']): string {
  if (usd === null) return 'Not known for this model'
  if (usd < 0.01) return 'Under 0.01 USD'
  return `About ${usd.toFixed(2)} USD`
}

export const plural = (n: number, one: string, many = `${one}s`): string =>
  `${n.toLocaleString()} ${n === 1 ? one : many}`

const EMAIL = /^[^\s@<>",;]+@[^\s@<>",;]+\.[^\s@<>",;]+$/

export const isEmail = (value: string): boolean => EMAIL.test(value.trim())

/** Accepts "Name <a@b.c>", "a@b.c", and lists separated by commas, semicolons or lines. */
export function parseAddresses(input: string): { valid: Address[]; invalid: string[] } {
  const valid: Address[] = []
  const invalid: string[] = []
  const parts = input.match(/(?:"[^"]*"|[^,;\n])+/g) ?? []
  for (const part of parts) {
    const text = part.trim()
    if (!text) continue
    const named = /^"?([^"<]*)"?\s*<([^>]+)>$/.exec(text)
    const email = (named?.[2] ?? text).trim()
    if (isEmail(email)) valid.push({ name: named?.[1]?.trim() || null, email })
    else invalid.push(text)
  }
  return { valid, invalid }
}

/** The one address in what was typed or pasted, such as "Sam <sam@example.com>". */
export function addressIn(input: string): string | null {
  const { valid, invalid } = parseAddresses(input)
  return valid.length === 1 && !invalid.length ? valid[0]!.email : null
}

/** Reads a mailto: link. Copies are left out, as they are easy to miss. */
export function readMailto(link: string): { to: Address[]; subject: string; body: string } | null {
  if (!/^mailto:/i.test(link)) return null
  const [address = '', query = ''] = link.slice(7).split(/\?(.*)/s)
  // A plus sign is a plus sign here, not a space.
  const fields = new URLSearchParams(query.replaceAll('+', '%2B'))
  const field = (name: string) => [...fields].find(([key]) => key.toLowerCase() === name)?.[1] ?? ''
  let to = address
  try {
    to = decodeURIComponent(address)
  } catch {
    // A stray percent sign: use the address as it is written.
  }
  return {
    to: parseAddresses([to, field('to')].join(',')).valid,
    subject: field('subject').replace(/\s+/g, ' ').trim(),
    body: field('body').replaceAll('\r\n', '\n'),
  }
}
