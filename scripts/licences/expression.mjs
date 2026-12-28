// Reads the licence a package declares, and picks one where it offers several.

/** In order of preference. A licence that is not here is a question for the owner. */
/** Permissive licences only. Copyleft and limits on use are never accepted in general. */
export const ACCEPTED = [
  'MIT',
  'MIT-0',
  '0BSD',
  'ISC',
  'Zlib',
  'BSD-2-Clause',
  'BSD-3-Clause',
  'BSL-1.0',
  'Apache-2.0',
  'Apache-2.0 WITH LLVM-exception',
  'Unicode-3.0',
  'Unicode-DFS-2016',
  'CC0-1.0',
  'Unlicense',
]
const FONTS_ONLY = ['OFL-1.1']

/**
 * Every way to satisfy the expression, each as a list of licences.
 * `A AND (B OR C)` gives [[A, B], [A, C]].
 */
export function alternatives(expression) {
  // Older packages write "MIT/Apache-2.0", which means OR.
  const words = (expression ?? '').replaceAll('/', ' OR ').match(/[()]|[^\s()]+/g) ?? []
  const unreadable = () => new Error(`the licence "${expression ?? ''}" cannot be read`)
  let at = 0

  function either() {
    const all = both()
    while (words[at] === 'OR') {
      at++
      all.push(...both())
    }
    return all
  }
  function both() {
    let all = one()
    while (words[at] === 'AND') {
      at++
      const next = one()
      all = all.flatMap((a) => next.map((b) => [...new Set([...a, ...b])]))
    }
    return all
  }
  function one() {
    const word = words[at++]
    if (word === '(') {
      const inner = either()
      if (words[at++] !== ')') throw unreadable()
      return inner
    }
    if (!word || /^(\)|AND|OR|WITH)$/.test(word)) throw unreadable()
    if (words[at] !== 'WITH') return [[word]]
    const exception = words[at + 1]
    if (!exception || /^([()]|AND|OR|WITH)$/.test(exception)) throw unreadable()
    at += 2
    return [[`${word} WITH ${exception}`]]
  }

  const all = either()
  if (at !== words.length) throw unreadable()
  return all
}

const acceptedFor = ({ font = false, also = [] } = {}) => [
  ...ACCEPTED,
  ...(font ? FONTS_ONLY : []),
  ...also,
]
export const isAccepted = (id, options) => acceptedFor(options).includes(id)

/**
 * The acceptable ways, best first. Throws if there is none. `also` has licences
 * that are accepted for this one package.
 */
export function choices(expression, options) {
  const accepted = acceptedFor(options)
  const all = alternatives(expression)
  const good = all.filter((ids) => ids.every((id) => accepted.includes(id)))
  if (good.length === 0) {
    const unknown = [...new Set(all.flat())].filter((id) => !accepted.includes(id))
    throw new Error(`the licence ${unknown.join(', ')} is not on the list of accepted ones`)
  }
  const rank = (ids) => Math.max(...ids.map((id) => accepted.indexOf(id)))
  return good.sort((a, b) => rank(a) - rank(b) || a.length - b.length)
}
