// Stops a release that is not ready, before anything is built.
// Run with: node .github/scripts/check-release.mjs v1.2.0
import { existsSync, readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { notesFor, versionOf } from './release-notes.mjs'

/** Whether release.yml has the job that signs and lists updates. */
export const hasFeed = (workflow) => /^jobs:$[^]*^ {2}feed:/m.test(workflow)

/** Our own packages in Cargo.lock. All others have a source. */
const ownPackages = (cargoLock) =>
  cargoLock
    .split(/^\[\[package\]\]$/m)
    .slice(1)
    .filter((entry) => !/^source = /m.test(entry))
    .map((entry) => ({
      name: /^name = "(.+)"$/m.exec(entry)?.[1],
      actual: /^version = "(.+)"$/m.exec(entry)?.[1],
    }))

/** What only a stable release needs. A trial may go on without it. */
function stableProblems({ teamId, workflow }) {
  const found = []
  if (!/^[A-Z0-9]{10}$/.test(teamId?.trim() ?? '')) {
    found.push(
      'Put your Team ID, ten capital letters and digits from Apple, into .github/apple-team-id.',
    )
  }
  if (!hasFeed(workflow)) {
    found.push(
      'release.yml has no job "feed", so users would never get an update. ' +
        'Add it first, or use a tag such as v1.2.0-rc.1.',
    )
  }
  return found
}

export function problems(files) {
  const { tag, packageJson, cargoToml, cargoLock, tauriConfig } = files
  const found = []
  const version = versionOf(tag)

  const cargoVersion = /^\[workspace\.package\]\s*$[^[]*?^version\s*=\s*"([^"]+)"/m.exec(
    cargoToml,
  )?.[1]
  const versions = { 'package.json': JSON.parse(packageJson).version, 'Cargo.toml': cargoVersion }
  for (const [file, actual] of Object.entries(versions)) {
    if (version && actual !== version) {
      found.push(`${file} has version ${actual ?? 'missing'}, but the tag says ${version}.`)
    }
  }

  const own = ownPackages(cargoLock)
  if (own.length === 0) found.push('Cargo.lock has none of our packages. Run cargo check.')
  for (const { name, actual } of own) {
    if (version && actual !== version) {
      const fix = 'Run cargo update --workspace --offline.'
      found.push(`${name} in Cargo.lock has version ${actual}, but the tag says ${version}. ${fix}`)
    }
  }

  const { bundle, productName } = JSON.parse(tauriConfig)
  if (!bundle?.publisher || bundle.publisher.startsWith('REPLACE ME')) {
    found.push('Set bundle.publisher in src-tauri/tauri.conf.json to the legal publisher name.')
  } else if (bundle.publisher === productName) {
    found.push(
      'bundle.publisher must differ from productName. The Microsoft Store rejects a match.',
    )
  }

  // Also says when the tag is not a version.
  found.push(...notesFor(files.changelog, tag).problems)
  if (version && !version.includes('-')) found.push(...stableProblems(files))
  return found
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const at = (path) => new URL(`../../${path}`, import.meta.url)
  const read = (path) => readFileSync(at(path), 'utf8')
  const team = '.github/apple-team-id'
  const found = problems({
    tag: process.argv[2],
    packageJson: read('package.json'),
    cargoToml: read('Cargo.toml'),
    cargoLock: read('Cargo.lock'),
    tauriConfig: read('src-tauri/tauri.conf.json'),
    changelog: read('CHANGELOG.md'),
    teamId: existsSync(at(team)) ? read(team) : undefined,
    workflow: read('.github/workflows/release.yml'),
  })
  for (const problem of found) console.error(process.env.CI ? `::error::${problem}` : problem)
  if (found.length > 0) process.exit(1)
  console.log(`${process.argv[2]} is ready to build.`)
}
