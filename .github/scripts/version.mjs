// Works out the next version from the tags and the commits. Runs nothing itself.
const NUMBER = '(?:0|[1-9]\\d*)'
const SUFFIX = `(?:${NUMBER}|\\d*[A-Za-z-][0-9A-Za-z-]*)`
const VERSION = new RegExp(
  `^(${NUMBER})\\.(${NUMBER})\\.(${NUMBER})(?:-(${SUFFIX}(?:\\.${SUFFIX})*))?$`,
)

// The types that commitlint accepts here. Any other, such as "feature:", has to be noticed.
const CONVENTION =
  /^(build|chore|ci|docs|feat|fix|perf|refactor|revert|style|test)(?:\([^()]*\))?(!)?:\s+(\S.*)$/i
// A footer goes on until an empty line or the next footer.
const FOOTER = /^BREAKING[ -]CHANGE:(.*(?:\n(?![\w-]+(?:: | #)|BREAKING CHANGE:|\s*$).*)*)/gm

const LEVELS = ['none', 'fix', 'feature', 'breaking']
const LEVEL_OF = { feat: 'feature', fix: 'fix', perf: 'fix' }

/** Takes out what could steer a terminal or turn the reading direction. */
export const withoutControls = (text) =>
  text.replace(/[^\P{Cc}\n\t]|[\u202a-\u202e\u2066-\u2069]/gu, '')

/** Text from outside on one line, without control characters. */
export const clean = (text) => withoutControls(text.replace(/\s+/g, ' ')).trim()

/** The three numbers and the parts of the suffix, or undefined if it is not a version. */
export function parse(version) {
  const [, major, minor, patch, suffix] = VERSION.exec(version) ?? []
  if (major === undefined) return undefined
  return { numbers: [major, minor, patch].map(Number), suffix: suffix?.split('.') ?? [] }
}

export const isStable = (version) => parse(version)?.suffix.length === 0

/** Below zero if a comes before b, as Semantic Versioning orders them. */
export function compare(a, b) {
  for (const [i, number] of a.numbers.entries()) {
    if (number !== b.numbers[i]) return number - b.numbers[i]
  }
  // The version itself comes after its pre-releases.
  if (a.suffix.length === 0 || b.suffix.length === 0) return b.suffix.length - a.suffix.length
  for (const [i, part] of a.suffix.entries()) {
    const other = b.suffix[i]
    if (other === undefined) return 1
    if (part === other) continue
    const numeric = [part, other].map((text) => /^\d+$/.test(text))
    if (numeric[0] && numeric[1]) return Number(part) - Number(other)
    if (numeric[0] !== numeric[1]) return numeric[0] ? -1 : 1
    return part < other ? -1 : 1
  }
  return a.suffix.length - b.suffix.length
}

/** The versions among the tags, the highest first. Other tags do not count. */
export function versionsOf(tags) {
  return tags
    .filter((tag) => tag.startsWith('v') && parse(tag.slice(1)))
    .map((tag) => tag.slice(1))
    .sort((a, b) => compare(parse(b), parse(a)))
}

/** Reads a commit given as its hash, its subject and its body, each on lines of their own. */
export function readCommit(raw) {
  const [hash, firstLine = '', ...rest] = raw.split('\n')
  const subject = clean(firstLine)
  const [, type, mark, description] = CONVENTION.exec(subject) ?? []
  const footers = [...rest.join('\n').replaceAll('\r', '').matchAll(FOOTER)]
  return {
    hash,
    type: type?.toLowerCase(),
    breaking: Boolean(mark) || footers.length > 0,
    subject,
    text: clean(footers.map(([, text]) => text).join(' ')) || description || subject,
  }
}

/** The subject without the number of its pull request. */
const plain = (subject) => subject.replace(/ \(#\d+\)$/, '')

/** Leaves out each commit that a later one took back, with the one that did. Newest first. */
export function withoutReverted(commits) {
  const takenBack = new Map()
  const gone = new Set()
  for (const commit of commits) {
    const subject = plain(commit.subject)
    if (takenBack.has(subject)) {
      gone.add(commit).add(takenBack.get(subject))
      takenBack.delete(subject)
      continue
    }
    const [, quoted, typed] = /^(?:Revert "(.+)"|revert(?:\([^()]*\))?: (.+))$/.exec(subject) ?? []
    if (quoted ?? typed) takenBack.set(plain(quoted ?? typed), commit)
  }
  return commits.filter((commit) => !gone.has(commit))
}

/** Below 1.0.0 a breaking change raises the minor version. Only a person decides on 1.0.0. */
export function raise([major, minor, patch], level) {
  if (level === 'breaking' && major > 0) return [major + 1, 0, 0]
  if (level === 'breaking' || level === 'feature') return [major, minor + 1, 0]
  return [major, minor, patch + 1]
}

function suggest(from, commits) {
  const levels = commits.map(({ type, breaking }) =>
    breaking ? 'breaking' : (LEVEL_OF[type] ?? 'none'),
  )
  const highest = Math.max(0, ...levels.map((level) => LEVELS.indexOf(level)))
  return highest === 0 ? undefined : raise(parse(from).numbers, LEVELS[highest]).join('.')
}

/** `commits` are those after `since`, or without it after the last stable tag. */
export function nextVersion({ named, rc = false, since, tags, commits }) {
  const versions = versionsOf(tags)
  const from = since?.slice(1) ?? versions.find(isStable)
  const suggested = from && isStable(from) ? suggest(from, commits) : undefined
  const stop = (problem) => ({ problems: [problem] })

  if (named === undefined) {
    const example = 'Name the version, such as: pnpm release:prepare 1.2.0'
    if (since) return stop(`With --since no version is worked out. ${example}`)
    if (!from) return stop(`There is no stable release yet to count from. ${example}`)
    if (!suggested) return stop(`No commit since v${from} calls for a release. ${example}`)
  } else if (!parse(named)) {
    return stop(`"${clean(named)}" is not a version. Use one such as 1.2.0 or 1.2.0-rc.1.`)
  } else if (rc && !isStable(named)) {
    return stop('With --rc, name the version without a suffix. The command adds -rc.1 or higher.')
  }

  let version = named ?? suggested
  if (rc) {
    const prefix = `${version}-rc.`
    const used = versions
      .filter((other) => other.startsWith(prefix))
      .map((other) => other.slice(prefix.length))
      .filter((number) => /^\d+$/.test(number))
    version = prefix + (Math.max(0, ...used.map(Number)) + 1)
  }
  if (versions.length > 0 && compare(parse(version), parse(versions[0])) <= 0) {
    return stop(`${version} is not higher than the tag v${versions[0]}. Name a higher version.`)
  }

  const found = { version, problems: [] }
  const numbers = (text) => ({ numbers: parse(text).numbers, suffix: [] })
  if (suggested && compare(numbers(suggested), numbers(version)) > 0) {
    found.hint = `The commits since v${from} suggest ${suggested}. Going on with ${version}.`
  }
  return found
}
