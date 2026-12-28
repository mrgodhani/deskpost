// Run with: node --test .github/scripts/draft-release.test.mjs
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { delimiter, join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { draft } from './draft-release.mjs'

// A small GitHub in a file. It notes each call, and can be told to misbehave.
const standIn = `#!/usr/bin/env node
const { createHash } = require('node:crypto')
const { readFileSync, writeFileSync } = require('node:fs')
const { basename } = require('node:path')
const args = process.argv.slice(2)
const state = JSON.parse(readFileSync(process.env.GH_STATE, 'utf8'))
const save = () => writeFileSync(process.env.GH_STATE, JSON.stringify(state))
const option = (name) => args[args.indexOf(name) + 1]
state.calls.push(args)
save()
const [group, action, tag] = args
if (state.fails === (action ?? group) || state.fails === group) {
  console.error('gh: Server Error (HTTP 502)')
  process.exit(1)
}
if (group === 'api') {
  if (state.late > 0) state.late -= 1
  else state.releases.flatMap(({ assets }) => assets).forEach((file) => (file.digest ??= file.real))
  save()
  const pages = [state.releases.slice(0, 1), state.releases.slice(1)]
  console.log(state.garbage ?? JSON.stringify(pages))
  process.exit()
}
const release = state.releases.find(({ tag_name }) => tag_name === tag)
const describe = () => ({
  name: option('--title'),
  body: readFileSync(option('--notes-file'), 'utf8'),
  prerelease: args.some((arg) => arg === '--prerelease' || arg === '--prerelease=true'),
})
if (action === 'create') {
  state.releases.push({ tag_name: tag, draft: args.includes('--draft'), assets: [], ...describe() })
} else if (action === 'edit') {
  Object.assign(release, describe())
} else if (action === 'delete-asset') {
  release.assets = release.assets.filter(({ name }) => name !== args[3] || state.keeps)
} else if (action === 'upload') {
  for (const path of args.slice(3).filter((arg) => arg !== '--clobber')) {
    const hash = createHash('sha256').update(readFileSync(path)).digest('hex')
    const name = basename(path)
    release.assets = release.assets.filter((file) => file.name !== name)
    const real = 'sha256:' + (state.damages === name ? '0'.repeat(64) : hash)
    if (state.loses !== name) release.assets.push({ name, digest: null, real })
  }
}
save()
`

const unsigned = [
  'Sortwren_1.2.0-rc.1_universal-unsigned.dmg',
  'Sortwren_1.2.0-rc.1_amd64.deb',
  'Sortwren-licences.txt',
]
const stable = [
  'Sortwren_1.2.0_universal.dmg',
  'Sortwren_1.2.0_universal.app.tar.gz',
  'Sortwren_1.2.0_amd64.deb',
  'Sortwren-licences.txt',
  'latest.json',
]

function setUp(t, { tag = 'v1.2.0', files = stable, ...state } = {}) {
  const root = mkdtempSync(join(tmpdir(), 'draft-release-'))
  const before = { PATH: process.env.PATH, GH_STATE: process.env.GH_STATE }
  t.after(() => {
    process.env.PATH = before.PATH
    delete process.env.GH_STATE
    rmSync(root, { recursive: true })
  })
  const folder = join(root, 'files')
  const notesFile = join(root, 'notes.md')
  mkdirSync(folder)
  for (const name of files) writeFileSync(join(folder, name), `made-up ${name}`)
  writeFileSync(notesFile, '- Zebras are faster\n')
  writeFileSync(join(root, 'gh'), standIn, { mode: 0o755 })
  process.env.GH_STATE = join(root, 'state.json')
  process.env.PATH = `${root}${delimiter}${before.PATH}`
  writeFileSync(process.env.GH_STATE, JSON.stringify({ calls: [], releases: [], ...state }))
  return {
    folder,
    notesFile,
    run: () => draft({ tag, folder, notesFile, pause: 0 }),
    state: () => JSON.parse(readFileSync(process.env.GH_STATE, 'utf8')),
  }
}

const release = (overrides = {}) => ({
  tag_name: 'v1.2.0',
  draft: true,
  name: 'Old title',
  body: 'Old notes',
  prerelease: true,
  assets: [],
  ...overrides,
})
const names = ({ assets }) => assets.map(({ name }) => name).sort()
const changes = ({ calls }) => calls.filter(([group]) => group !== 'api')

test('a first run makes the draft with title, notes and checked files', async (t) => {
  const { run, state, folder } = setUp(t, {
    releases: [release({ tag_name: 'v1.1.0', draft: false })],
  })
  assert.deepEqual(await run(), [])
  const [other, made] = state().releases
  // Otherwise GitHub would make a tag of its own when this one is gone.
  const create = changes(state()).find(([, action]) => action === 'create')
  assert.ok(create.includes('--verify-tag'))
  assert.equal(other.name, 'Old title')
  assert.equal(made.draft, true)
  assert.equal(made.name, 'Sortwren 1.2.0')
  assert.equal(made.body, '- Zebras are faster\n')
  assert.equal(made.prerelease, false)
  assert.deepEqual(names(made), [...stable, 'SHA256SUMS'].sort())

  const sums = readFileSync(join(folder, 'SHA256SUMS'), 'utf8')
  assert.equal(sums.trim().split('\n').length, stable.length)
  assert.doesNotMatch(sums, /SHA256SUMS/)
  const digest = createHash('sha256').update(sums).digest('hex')
  assert.equal(made.assets.find(({ name }) => name === 'SHA256SUMS').digest, `sha256:${digest}`)
})

test('marks a pre-release, and warns in the title when it is unsigned', async (t) => {
  const { run, state } = setUp(t, { tag: 'v1.2.0-rc.1', files: unsigned })
  assert.deepEqual(await run(), [])
  const [made] = state().releases
  assert.equal(made.prerelease, true)
  assert.equal(made.name, 'Sortwren 1.2.0-rc.1 (unsigned, do not publish)')
})

test('a second run replaces files, title and notes, and removes other files', async (t) => {
  const assets = [
    { name: 'latest.json', digest: 'sha256:old' },
    { name: 'forgotten.zip', digest: 'sha256:old' },
  ]
  const { run, state } = setUp(t, { releases: [release({ assets })] })
  assert.deepEqual(await run(), [])
  assert.deepEqual(await run(), [])
  const { releases } = state()
  assert.equal(releases.length, 1)
  assert.equal(releases[0].draft, true)
  assert.equal(releases[0].name, 'Sortwren 1.2.0')
  assert.equal(releases[0].body, '- Zebras are faster\n')
  assert.equal(releases[0].prerelease, false)
  assert.deepEqual(names(releases[0]), [...stable, 'SHA256SUMS'].sort())
})

test('stops without a change', async (t) => {
  const published = release({ draft: false })
  const cases = {
    'if the release is published': [{ releases: [published] }, /already published/],
    'if it is published beside a draft': [
      { releases: [release(), published] },
      /already published/,
    ],
    'if there are two drafts': [{ releases: [release(), release()] }, /2 drafts/],
    'if GitHub gives an error': [{ fails: 'api' }, /gh api .*HTTP 502/],
    'if GitHub answers something else': [{ garbage: 'secret notes' }, /not JSON/],
    'if a file is missing': [{ files: stable.slice(1) }, /universal\.dmg is missing/],
  }
  for (const [name, [state, reason]] of Object.entries(cases)) {
    await t.test(name, async (t) => {
      const github = setUp(t, state)
      const before = github.state().releases
      const found = await github.run().catch((error) => [error.message])
      assert.equal(found.length, 1)
      assert.match(found[0], reason)
      assert.doesNotMatch(found[0], /secret/)
      assert.deepEqual(changes(github.state()), [])
      assert.deepEqual(github.state().releases, before)
    })
  }
})

test('fails if a name or digest differs after the upload', async (t) => {
  const damaged = setUp(t, { damages: 'latest.json' })
  const [difference] = await damaged.run()
  assert.match(difference, /^latest\.json .*differs/)
  const lost = setUp(t, { loses: 'latest.json' })
  assert.match((await lost.run())[0], /^latest\.json .*not in the draft/)
  const releases = [release({ assets: [{ name: 'forgotten.zip', digest: 'sha256:old' }] })]
  const kept = setUp(t, { keeps: true, releases })
  assert.match((await kept.run())[0], /^forgotten\.zip is still in the draft/)
})

test('waits for digests that GitHub reports late', async (t) => {
  const { run, state } = setUp(t, { late: 3 })
  assert.deepEqual(await run(), [])
  assert.equal(state().calls.filter(([group]) => group === 'api').length, 4)
})

test('fails if an upload fails', async (t) => {
  await assert.rejects(setUp(t, { fails: 'upload' }).run(), /gh release upload failed.*HTTP 502/)
})

test('as a program, keeps the notes out of arguments and the log', (t) => {
  const { folder, notesFile, state } = setUp(t)
  const script = fileURLToPath(new URL('draft-release.mjs', import.meta.url))
  const start = (tag) =>
    spawnSync(process.execPath, [script, tag, folder, notesFile], {
      encoding: 'utf8',
      env: { ...process.env, CI: 'true' },
    })
  const good = start('v1.2.0')
  assert.equal(good.stderr, '')
  assert.equal(good.status, 0)
  assert.equal(good.stdout, 'Sortwren 1.2.0 is a draft with 6 files.\n')
  assert.doesNotMatch(JSON.stringify(state().calls), /Zebra/)

  const bad = start('v1.3.0')
  assert.equal(bad.status, 1)
  assert.match(bad.stderr, /^::error::Sortwren_1\.3\.0_universal\.dmg is missing/)
  assert.doesNotMatch(bad.stdout + bad.stderr, /Zebra/)
  assert.ok(existsSync(notesFile))
})
