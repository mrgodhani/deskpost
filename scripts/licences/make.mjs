// Makes the list of other people's software in the app, with its licences.
// Run with: pnpm notices. It stops, and leaves no list, when something is missing.
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'
import { interfaceParts } from './interface.mjs'
import { asText, entry, missingParts, pack, reviewProblems } from './list.mjs'
import { rustPackages, rustVersion } from './packages.mjs'
import { filesBelow, readTexts } from './texts.mjs'

export const ROOT = fileURLToPath(new URL('../../', import.meta.url))
export const LIST = 'licences/notices.json'
export const TEXT = 'licences/Sortwren-licences.txt'
const OWN = 'scripts/licences'

export const readChoices = (root = ROOT) =>
  JSON.parse(readFileSync(join(root, OWN, 'choices.json'), 'utf8'))

/** Changes with everything the list depends on, so an old list can be told from a new one. */
export function fingerprint(root = ROOT) {
  const hash = createHash('sha256')
  const texts = filesBelow(join(root, OWN, 'texts')).map((file) => `${OWN}/texts/${file}`)
  for (const file of ['Cargo.lock', 'pnpm-lock.yaml', `${OWN}/choices.json`, ...texts]) {
    hash
      .update(`${file}\0`)
      .update(readFileSync(join(root, file)))
      .update('\0')
  }
  return hash.digest('hex')
}

/** Reads everything and returns the entries with all problems found. */
export function collect(root = ROOT) {
  const read = (path) => readFileSync(join(root, path), 'utf8')
  const choices = readChoices(root)
  const copied = (file) => {
    const path = join(root, OWN, 'texts', file)
    return existsSync(path) ? readFileSync(path, 'utf8') : ''
  }
  const { shipped, building } = rustPackages()
  const rust = rustVersion()
  const workflow = (name) => {
    const path = `.github/workflows/${name}.yml`
    return [path, /^\s*RUST_VERSION: *(\S+)/m.exec(read(path))?.[1] ?? 'missing']
  }
  const problems = reviewProblems({
    choices,
    shipped,
    building,
    rust,
    files: filesBelow(join(root, OWN, 'texts')),
    workflows: Object.fromEntries(['ci', 'release'].map(workflow)),
  })

  const inBuild = building
    .filter((p) => choices.packages[p.name]?.systems)
    .map((p) => ({ ...p, systems: choices.packages[p.name].systems }))
  const rustItems = [...shipped, ...inBuild].map((p) => {
    const choice = choices.packages[p.name]
    return {
      name: choice?.as ?? p.name,
      version: choice?.asVersion ?? p.version,
      licence: p.license,
      authors: p.authors,
      systems: p.systems,
      source: choice?.source ?? `https://crates.io/crates/${p.name}/${p.version}`,
      download: `https://static.crates.io/crates/${p.name}/${p.name}-${p.version}.crate`,
      ...readTexts(dirname(p.manifest_path), { skip: choice?.skip, only: choice?.only }),
      choice,
    }
  })
  const parts = choices.parts.map((part) => ({ ...part, choice: part }))
  const screen = interfaceParts(root, choices.interface)
  problems.push(...screen.problems)

  const made = [...rustItems, ...parts, ...screen.items].map((item) => entry(item, { copied }))
  problems.push(...made.flatMap((m) => m.problems))
  const entries = made
    .map((m) => m.entry)
    .sort((a, b) => a.name.localeCompare(b.name, 'en') || a.version.localeCompare(b.version, 'en'))
  problems.push(...missingParts(entries))
  return { entries, problems }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  // First of all, so that a run that stops never leaves an old list behind.
  rmSync(join(ROOT, 'licences'), { recursive: true, force: true })
  const { entries, problems } = collect()
  if (problems.length > 0) {
    for (const problem of problems) console.error(process.env.CI ? `::error::${problem}` : problem)
    console.error(`\nNo list was made. Problems: ${problems.length}. See docs/release.md.`)
    process.exit(1)
  }
  mkdirSync(join(ROOT, 'licences'))
  writeFileSync(join(ROOT, LIST), JSON.stringify(pack(entries, fingerprint())))
  writeFileSync(join(ROOT, TEXT), asText(entries))
  console.log(`${entries.length} parts are listed in ${LIST} and ${TEXT}.`)
}
