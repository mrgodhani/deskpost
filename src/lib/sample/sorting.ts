import type { Backend } from '../api'
import { CATEGORY_COLORS, type Category, type Rule, type SortReason } from '../types'
import { FACTS, SAMPLE_CATEGORIES, SAMPLE_RULES, SAMPLE_THREADS } from './mail'
import { clone, fail, gone, type Stored } from './shared'

type Calls = Pick<
  Backend,
  'categories' | 'saveCategory' | 'deleteCategory' | 'rules' | 'saveRule' | 'deleteRule' | 'resort'
>

/** A category with the reason for it. */
export interface Decision {
  categoryId: string
  reason: SortReason
}

/** One rule before and after the person taught a sender. */
export interface RuleChange {
  before: Rule | null
  after: Rule | null
}

export interface Sorting {
  calls: Calls
  /** In the order of the list. */
  categories: () => Category[]
  /**
   * Puts a conversation in a category, or in none, as when the category is gone. `chosen`: by the
   * person, so no rule changes it.
   */
  file: (stored: Stored, decision: Decision | null, chosen?: boolean) => void
  /** Makes future mail of who wrote last go to a category, or stops doing so. */
  learn: (stored: Stored, categoryId: string | null) => RuleChange | null
  /** Takes back what was learned, unless the rule was edited since. */
  unlearn: (change: RuleChange) => void
}

const FIELDS: Record<Rule['field'], string> = {
  sender: 'sender',
  senderDomain: "sender's domain",
  recipient: 'recipient',
  subject: 'subject',
  body: 'message text',
  listId: 'mailing list',
}
const OPS: Record<Rule['op'], string> = {
  is: 'is',
  contains: 'contains',
  startsWith: 'starts with',
  endsWith: 'ends with',
}

const lower = (text: string) => text.trim().toLowerCase()
const length = (text: string) => [...text].length
const sameRule = (a: Rule | null, b: Rule | null) =>
  a === b || (!!a && !!b && (Object.keys(a) as (keyof Rule)[]).every((key) => a[key] === b[key]))

/**
 * Categories and rules in memory, with what the store checks (`store/categories.rs`). The built-in
 * checks are not here: `facts.json` has what they say of each conversation.
 */
export function createSorting(
  threads: Map<number, Stored>,
  /** The owner's address in an account. */
  owner: (accountId: string) => string,
  newId: () => number,
): Sorting {
  let categories = clone(SAMPLE_CATEGORIES)
  let rules = clone(SAMPLE_RULES)

  const exists = (id: string) => categories.some((category) => category.id === id)
  const inOrder = () => rules.toSorted((a, b) => a.position - b.position || a.id - b.id)
  const put = (rule: Rule) => (rules = [...rules.filter((r) => r.id !== rule.id), rule])
  const last = (all: { position: number }[]) => Math.max(-1, ...all.map((one) => one.position))

  /** The newest message from someone else. */
  const newest = ({ detail: { summary, messages } }: Stored) =>
    messages.findLast((message) => message.from.email !== owner(summary.accountId))

  const matches = (stored: Stored, { enabled, field, op, value }: Rule) => {
    const message = newest(stored)
    const wanted = lower(value)
    if (!enabled || !message) return false
    const test = (text: string, looked = wanted) => {
      const has = lower(text)
      if (op === 'is') return has === looked
      if (op === 'contains') return has.includes(looked)
      return op === 'startsWith' ? has.startsWith(looked) : has.endsWith(looked)
    }
    const person = ({ name, email }: { name: string | null; email: string }) =>
      test(email) || (name !== null && test(name))
    // The place in mail.json follows from the id.
    const listId = SAMPLE_THREADS[stored.detail.summary.id - 1]?.listId
    switch (field) {
      case 'sender':
        return person(message.from)
      case 'senderDomain':
        return test(
          message.from.email.split('@').at(-1)!,
          op === 'is' ? wanted.replace(/^@+/, '') : wanted,
        )
      case 'recipient':
        return [...message.to, ...message.cc].some(person)
      case 'subject':
        return test(message.subject)
      case 'body':
        return test(message.text)
      case 'listId':
        return !!listId && (test(listId) || test(listId.replace(/^.*<|>.*$/g, '')))
    }
  }

  const decide = (stored: Stored): Decision | null => {
    const rule = inOrder().find((one) => matches(stored, one))
    if (!rule) {
      const builtin = FACTS.builtin[stored.detail.summary.id - 1]
      return builtin && exists(builtin.categoryId) ? clone(builtin) : null
    }
    const value =
      length(rule.value) > 80 ? `${[...rule.value].slice(0, 80).join('').trimEnd()}…` : rule.value
    const text = `your rule says the ${FIELDS[rule.field]} ${OPS[rule.op]} “${value}”`
    return { categoryId: rule.categoryId, reason: { source: 'rule', text, ruleId: rule.id } }
  }

  const file: Sorting['file'] = (stored, decision, chosen = false) => {
    const there = !decision || exists(decision.categoryId)
    const none = { categoryId: null, reason: null }
    Object.assign(stored.detail.summary, (there && decision) || none)
    stored.chosen = there && chosen
  }

  /** Sorts mail in the inbox again, unless the person chose. Returns whether that changed it. */
  const sort = (stored: Stored) => {
    const { categoryId, reason } = stored.detail.summary
    if (stored.view !== 'inbox' || stored.chosen) return false
    const next = decide(stored)
    // The words of a reason name its rule and what it looks for.
    const kept = categoryId === (next?.categoryId ?? null) && reason?.text === next?.reason.text
    if (kept && reason?.ruleId === next?.reason.ruleId) return false
    file(stored, next)
    return true
  }

  const learn: Sorting['learn'] = (stored, categoryId) => {
    const sender = newest(stored)?.from.email.toLowerCase()
    if (!sender) return null
    const before =
      inOrder().find((r) => r.field === 'sender' && r.op === 'is' && lower(r.value) === sender) ??
      null
    if (!categoryId) {
      if (!before) return null
      rules = rules.filter((rule) => rule !== before)
      return { before, after: null }
    }
    // It goes first, because it is the person's latest word on that sender.
    const front = rules.length ? Math.min(...rules.map((rule) => rule.position)) : 1
    const after: Rule = {
      id: before?.id ?? newId(),
      field: 'sender',
      op: 'is',
      value: sender,
      categoryId,
      enabled: true,
      position: before?.position === front ? front : front - 1,
    }
    put(after)
    return { before, after }
  }

  const unlearn: Sorting['unlearn'] = ({ before, after }) => {
    const id = (after ?? before)?.id
    if (!sameRule(rules.find((rule) => rule.id === id) ?? null, after)) return
    rules = rules.filter((rule) => rule.id !== id)
    if (before && exists(before.categoryId)) put(before)
    for (const stored of threads.values())
      if (after && stored.detail.summary.reason?.ruleId === after.id) sort(stored)
  }

  const listed = () =>
    categories.toSorted((a, b) => a.position - b.position || (a.name < b.name ? -1 : 1))

  const calls: Calls = {
    categories: async () => clone(listed()),
    saveCategory: async (category) => {
      const invalid = (message: string) => fail('invalid_category', message)
      const name = category.name.trim()
      const description = category.description.trim()
      if (!name || length(name) > 40) invalid('Give the category a name of 1 to 40 characters.')
      if (!CATEGORY_COLORS.includes(category.color))
        invalid('Choose one of the listed colours for the category.')
      if (length(description) > 500) invalid('Keep the description under 500 characters.')
      if (categories.some((c) => c.id !== category.id && lower(c.name) === lower(name)))
        fail('category_exists', 'There is already a category with that name. Choose another name.')
      const saved: Category = { ...clone(category), name, description }
      if (!exists(saved.id))
        Object.assign(saved, { id: `category-${newId()}`, position: last(categories) + 1 })
      categories = [...categories.filter((c) => c.id !== saved.id), saved]
      return clone(saved)
    },
    deleteCategory: async (id) => {
      if (!exists(id)) gone('category')
      categories = categories.filter((category) => category.id !== id)
      rules = rules.filter((rule) => rule.categoryId !== id)
      for (const stored of threads.values())
        if (stored.detail.summary.categoryId === id) file(stored, null)
    },
    rules: async () => clone(inOrder()),
    saveRule: async (rule) => {
      const value = rule.value.trim()
      if (!value || length(value) > 500)
        fail('invalid_rule', 'Enter the text this rule should look for, up to 500 characters.')
      if (!exists(rule.categoryId)) gone('category')
      const saved: Rule = { ...clone(rule), value }
      if (!saved.id) Object.assign(saved, { id: newId(), position: last(rules) + 1 })
      else if (!rules.some((r) => r.id === saved.id)) gone('rule')
      put(saved)
      return clone(saved)
    },
    deleteRule: async (id) => {
      if (!rules.some((rule) => rule.id === id)) gone('rule')
      rules = rules.filter((rule) => rule.id !== id)
      // The mail stays where the rule put it.
      for (const { detail } of threads.values())
        if (detail.summary.reason?.ruleId === id) detail.summary.reason.ruleId = null
    },
    resort: async () => [...threads.values()].filter(sort).length,
  }

  return { calls, categories: listed, file, learn, unlearn }
}
