// Knows which files a release has. draft-release.mjs puts them on GitHub.
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { join } from 'node:path'

export const isUnsigned = (names) => names.some((name) => name.endsWith('-unsigned.dmg'))

/** Names every file that is missing or that nobody expects. */
export function fileProblems(tag, names) {
  const version = tag.slice(1)
  const prerelease = version.includes('-')
  // Only a trial may go on without a certificate. A stable release never does.
  const unsigned = prerelease && isUnsigned(names)
  const mac = `Sortwren_${version}_universal`
  const archive = `${mac}.app.tar.gz`

  const needed = [
    unsigned ? `${mac}-unsigned.dmg` : `${mac}.dmg`,
    `Sortwren_${version}_amd64.deb`,
    'Sortwren-licences.txt',
  ]
  if (!unsigned) needed.push(archive)
  if (!prerelease) needed.push('latest.json')
  const allowed = [...needed, archive]

  return [
    ...needed
      .filter((name) => !names.includes(name))
      .map((name) => `${name} is missing. Look at the job that makes it.`),
    ...names
      .filter((name) => !allowed.includes(name))
      .map((name) => `${name} does not belong to ${tag}. Look at the job that made it.`),
  ]
}

export const digest = (folder, name) =>
  createHash('sha256')
    .update(readFileSync(join(folder, name)))
    .digest('hex')

/** The text of SHA256SUMS, as "shasum -a 256 -c" reads it. */
export const checksums = (folder, names) =>
  names.map((name) => `${digest(folder, name)}  ${name}\n`).join('')
