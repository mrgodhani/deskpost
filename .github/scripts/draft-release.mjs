// Puts the files and notes of a release into a draft on GitHub. Only a person publishes it.
// Run with: node .github/scripts/draft-release.mjs v1.2.0 <folder of files> <file with notes>
import { execFileSync } from 'node:child_process'
import { readdirSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { setTimeout } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { checksums, digest, fileProblems, isUnsigned } from './draft-files.mjs'

const SUMS = 'SHA256SUMS'

export function gh(...args) {
  try {
    // All releases with their notes can be longer than the usual limit of 1 MB.
    return execFileSync('gh', args, { encoding: 'utf8', maxBuffer: 2 ** 26, stdio: 'pipe' })
  } catch (error) {
    const [reason] = (error.stderr || error.message).trim().split('\n')
    const command = args.slice(0, args[0] === 'api' ? 1 : 2).join(' ')
    throw new Error(`gh ${command} failed: ${reason}. Run this job again.`)
  }
}

/** Every release of a tag. Asking for one tag would leave out drafts, or show one of two. */
function releasesOf(tag) {
  const answer = gh('api', '--paginate', '--slurp', 'repos/{owner}/{repo}/releases?per_page=100')
  try {
    return JSON.parse(answer)
      .flat()
      .filter(({ tag_name }) => tag_name === tag)
  } catch {
    // The original error would quote the answer, which has notes in it.
    throw new Error('GitHub answered with something that is not JSON. Run this job again.')
  }
}

/** Compares the draft on GitHub with the files here. */
function differences(tag, folder, names) {
  const assets = releasesOf(tag).flatMap((release) => release.assets)
  const digests = new Map(assets.map((asset) => [asset.name, asset.digest]))
  return [
    ...names
      .filter((name) => !digests.has(name))
      .map((name) => `${name} is not in the draft after the upload. Run this job again.`),
    ...names
      .filter((name) => digests.has(name) && digests.get(name) !== `sha256:${digest(folder, name)}`)
      .map((name) => `${name} in the draft differs from the file built here. Run this job again.`),
    ...[...digests.keys()]
      .filter((name) => !names.includes(name))
      .map((name) => `${name} is still in the draft but does not belong there. Delete it.`),
  ]
}

export const titleOf = (tag, names) =>
  `Sortwren ${tag.slice(1)}${isUnsigned(names) ? ' (unsigned, do not publish)' : ''}`

/** Makes the draft, or brings the one that exists up to date. Returns what is wrong. */
export async function draft({ tag, folder, notesFile, pause = 5000 }) {
  const built = readdirSync(folder).filter((name) => name !== SUMS)
  const found = fileProblems(tag, built)
  if (found.length > 0) return found

  const releases = releasesOf(tag)
  if (releases.some((release) => !release.draft)) {
    return [`${tag} is already published. Release a new version instead of replacing its files.`]
  }
  if (releases.length > 1) {
    return [`There are ${releases.length} drafts for ${tag}. Delete them, then run this job again.`]
  }

  writeFileSync(join(folder, SUMS), checksums(folder, built))
  const names = [...built, SUMS]
  const about = ['--title', titleOf(tag, built), '--notes-file', notesFile]
  about.push(`--prerelease=${tag.includes('-')}`)
  if (releases.length === 0) {
    gh('release', 'create', tag, '--draft', '--verify-tag', ...about)
  } else {
    gh('release', 'edit', tag, ...about)
    const extra = releases[0].assets.filter(({ name }) => !names.includes(name))
    for (const { name } of extra) gh('release', 'delete-asset', tag, name, '--yes')
  }
  gh('release', 'upload', tag, ...names.map((name) => join(folder, name)), '--clobber')

  // GitHub can report a digest late, so this asks for one minute.
  let wrong = differences(tag, folder, names)
  for (let again = 0; again < 12 && wrong.length > 0; again += 1) {
    await setTimeout(pause)
    wrong = differences(tag, folder, names)
  }
  return wrong
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [tag, folder, notesFile] = process.argv.slice(2)
  const found = await draft({ tag, folder, notesFile }).catch((error) => [error.message])
  for (const problem of found) console.error(process.env.CI ? `::error::${problem}` : problem)
  if (found.length > 0) process.exit(1)
  const names = readdirSync(folder)
  console.log(`${titleOf(tag, names)} is a draft with ${names.length} files.`)
}
