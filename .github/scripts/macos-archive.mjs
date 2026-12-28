// Makes the archive that the app's updater downloads, from the finished app.
// Run after macos-bundle.mjs, with: node .github/scripts/macos-archive.mjs
import { existsSync, readFileSync, rmSync } from 'node:fs'
import { APP, RELEASE, fileNames, main, releaseVersion, run, said } from './macos-shared.mjs'

/**
 * Reads the names that `tar -t` lists. The updater drops the first part of each
 * path and unpacks the rest, so an entry beside the app breaks the update.
 */
export function entryProblems(listing) {
  const entries = listing.split('\n').filter(Boolean)
  if (entries.length === 0) return ['The update archive is empty.']
  return entries
    .filter((entry) => {
      const [first, ...rest] = entry.split('/')
      return first !== APP || rest.some((part) => /^\.{1,2}$|^\._/.test(part))
    })
    .map((entry) => `The update archive has "${entry}", which breaks the update.`)
}

export async function archiveProblems(file) {
  // Without this option, tar on a Mac does not list the "._" files that it wrote.
  const list = await run('tar', ['--options', '!mac-ext', '-tzf', file])
  if (list.status !== 0) return [`The update archive could not be read: ${said(list)}`]
  return entryProblems(list.stdout)
}

async function archive() {
  const names = fileNames(releaseVersion(process.env, readFileSync('package.json', 'utf8')))
  if (!existsSync(`out/${names.image}`)) {
    if (existsSync(`out/${names.unsigned}`)) {
      console.log('No update archive, because the app is not signed.')
      return
    }
    return [`There is no out/${names.image}. Run macos-bundle.mjs first.`]
  }

  const file = `out/${names.archive}`
  const plain = ['--no-xattrs', '--no-mac-metadata', '--no-acls', '--no-fflags']
  const owner = ['--uid', '0', '--gid', '0']
  let problems = ['The update archive was not finished.']
  try {
    const made = await run(
      'tar',
      [...plain, ...owner, '-czf', file, '-C', `${RELEASE}/bundle/macos`, APP],
      { env: { ...process.env, COPYFILE_DISABLE: '1' } },
    )
    problems =
      made.status === 0
        ? await archiveProblems(file)
        : [`The update archive could not be made: ${said(made)}`]
  } finally {
    if (problems.length > 0) rmSync(file, { force: true })
  }
  if (problems.length === 0) console.log(`Made ${file}.`)
  return problems
}

if (import.meta.main) await main(archive)
