// Prints the notes of one release from CHANGELOG.md, or says why they are not ready.
// Run with: node .github/scripts/release-notes.mjs v1.2.0
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

const VERSION = /^\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?$/

// GitHub notifies whoever is named, also when the @ is written as an entity.
const UNWANTED = [
  [/\[draft\\?\]/i, 'still has a [draft] mark. Rewrite the line for users, or delete it.'],
  [/<[a-z/!?]/i, 'has HTML. Use Markdown, and write addresses without < and >.'],
  [/!\[/, 'has an image. Leave it out.'],
  [/(?:(?<![a-z\d])@|&(?:#0*64|#x0*40|commat);)[a-z\d]/i, 'has an @name. Leave out the @.'],
]

/** "1.2.0" for "v1.2.0", and undefined for a tag that is not a version. */
export function versionOf(tag) {
  return tag?.startsWith('v') && VERSION.test(tag.slice(1)) ? tag.slice(1) : undefined
}

/** The section of a tag without its heading. Problems name the line, never its text. */
export function notesFor(changelog, tag) {
  const failed = (...problems) => ({ notes: '', problems })
  const version = versionOf(tag)
  if (!version) return failed(`The tag "${tag}" is not a version. Use a tag such as v1.2.0.`)

  const lines = changelog.split(/\r?\n/)
  const headings = lines.flatMap((line, index) => {
    const title = /^##\s+(.*?)\s*$/.exec(line)?.[1]
    return title === undefined ? [] : [{ title, index }]
  })
  const [start, again] = headings.filter(({ title }) => title === version)
  if (!start) {
    return failed(`CHANGELOG.md has no section "## ${version}". Add one with the notes.`)
  }
  if (again) {
    const places = `${start.index + 1} and ${again.index + 1}`
    return failed(`CHANGELOG.md has two sections "## ${version}", on lines ${places}. Keep one.`)
  }

  const next = headings.find(({ index }) => index > start.index)
  const section = lines.slice(start.index + 1, next?.index)
  const problems = section.flatMap((line, index) =>
    UNWANTED.filter(([pattern]) => pattern.test(line)).map(
      ([, reason]) => `CHANGELOG.md line ${start.index + index + 2} ${reason}`,
    ),
  )
  if (section.every((line) => /^\s*(#.*)?$/.test(line))) {
    problems.push(
      `CHANGELOG.md line ${start.index + 1} starts a section with no notes. Write them.`,
    )
  }
  // Otherwise everything after such a heading would be left out without a word.
  if (next && !VERSION.test(next.title)) {
    problems.push(
      `CHANGELOG.md line ${next.index + 1} is not a version. Use a third level heading.`,
    )
  }
  return problems.length > 0 ? failed(...problems) : { notes: section.join('\n').trim(), problems }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const changelog = readFileSync(new URL('../../CHANGELOG.md', import.meta.url), 'utf8')
  const { notes, problems } = notesFor(changelog, process.argv[2])
  for (const problem of problems) console.error(process.env.CI ? `::error::${problem}` : problem)
  if (problems.length > 0) process.exit(1)
  console.log(notes)
}
