// Run with: node --test .github/scripts/check-release.test.mjs
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import {
  cpSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { problems } from './check-release.mjs'

const root = fileURLToPath(new URL('../../', import.meta.url))

/** Starts the script as the workflow does, on the files of this repository or of a copy. */
const run = (tag, { folder = root, env = {} } = {}) =>
  spawnSync(process.execPath, [join(folder, '.github/scripts/check-release.mjs'), tag], {
    encoding: 'utf8',
    env: { ...process.env, CI: '', APPLE_TEAM_ID: '', ...env },
  })
const { version } = JSON.parse(readFileSync(new URL('../../package.json', import.meta.url), 'utf8'))

/** Two packages of ours, and one of somebody else, which has a source. */
const lock = (app = '1.2.0', core = '1.2.0') => `version = 4

[[package]]
name = "adler2"
version = "2.0.1"
source = "registry+https://github.com/rust-lang/crates.io-index"

[[package]]
name = "deskpost"
version = "${app}"
dependencies = [
 "deskpost-core",
]

[[package]]
name = "deskpost-core"
version = "${core}"
`
const input = (overrides = {}) => ({
  tag: 'v1.2.0',
  packageJson: '{"version":"1.2.0"}',
  cargoToml:
    '[workspace]\nmembers = []\n\n[workspace.package]\nedition = "2024"\nversion = "1.2.0"\n',
  tauriConfig: '{"productName":"Deskpost","bundle":{"publisher":"Example Ltd"}}',
  cargoLock: lock(),
  changelog: '# Changelog\n\n## 1.2.0\n\n- Search is faster\n',
  teamId: 'ABCDE12345',
  workflow: 'jobs:\n  check:\n    steps: []\n  feed:\n    steps: []\n',
  ...overrides,
})
const prerelease = (overrides = {}) => {
  const version = '1.2.0-beta.1'
  return input({
    tag: `v${version}`,
    packageJson: `{"version":"${version}"}`,
    cargoToml: `[workspace.package]\nversion = "${version}"\n`,
    cargoLock: lock(version, version),
    changelog: `## ${version}\n\n- A trial\n`,
    ...overrides,
  })
}

test('accepts matching versions and a real publisher', () => {
  assert.deepEqual(problems(input()), [])
})

test('accepts a prerelease', () => {
  assert.deepEqual(problems(prerelease()), [])
})

test('rejects a tag that is not a version', () => {
  assert.match(problems(input({ tag: 'latest' }))[0], /not a version/)
  assert.match(problems(input({ tag: undefined }))[0], /not a version/)
})

test('names each file whose version differs from the tag', () => {
  const cargoLock = lock('1.3.0', '1.3.0')
  const changelog = '## 1.3.0\n\n- Text\n'
  const found = problems(input({ tag: 'v1.3.0', cargoLock, changelog }))
  assert.equal(found.length, 2)
  assert.match(found[0], /package\.json/)
  assert.match(found[1], /Cargo\.toml/)
})

test('does not take a dependency version for the workspace version', () => {
  const cargoToml = '[workspace.package]\nedition = "2024"\n\n[dependencies.x]\nversion = "1.2.0"\n'
  assert.match(problems(input({ cargoToml }))[0], /missing/)
})

test('rejects a missing, placeholder or product-name publisher', () => {
  for (const publisher of ['""', '"REPLACE ME: legal publisher name"', '"Deskpost"']) {
    const tauriConfig = `{"productName":"Deskpost","bundle":{"publisher":${publisher}}}`
    assert.equal(problems(input({ tauriConfig })).length, 1, publisher)
  }
})

test('names each of our packages with another version in Cargo.lock', () => {
  const [found, ...others] = problems(input({ cargoLock: lock('1.2.0', '1.1.0') }))
  assert.deepEqual(others, [])
  assert.match(found, /deskpost-core in Cargo\.lock has version 1\.1\.0/)
  assert.match(problems(input({ cargoLock: 'version = 4\n' }))[0], /none of our packages/)
})

test('stops for notes that are missing or not fit to publish, also for a prerelease', () => {
  assert.match(problems(input({ changelog: '# Changelog\n' }))[0], /no section "## 1\.2\.0"/)
  assert.match(problems(input({ changelog: '## 1.2.0\n\n- <b>Text\n' }))[0], /line 3/)
  assert.equal(problems(prerelease({ changelog: '# Changelog\n' })).length, 1)
})

test('a stable release needs the Team ID, a prerelease does not', () => {
  const wrong = ['abcde12345', 'ABCDE1234', 'ABCDE123456', 'ABCDE12345\n', ' ABCDE12345']
  for (const teamId of [undefined, '', ...wrong]) {
    const found = problems(input({ teamId }))
    assert.equal(found.length, 1, teamId)
    assert.match(found[0], /variable APPLE_TEAM_ID/)
    assert.deepEqual(problems(prerelease({ teamId })), [])
  }
})

test('a stable release needs the job feed, a prerelease does not', () => {
  const workflow = 'env:\n  feed: no\njobs:\n  # feed:\n  check:\n    needs: feed\n'
  const found = problems(input({ workflow }))
  assert.equal(found.length, 1)
  assert.match(found[0], /no job "feed"/)
  assert.deepEqual(problems(prerelease({ workflow })), [])
})

test('this repository has one version everywhere and a real publisher', () => {
  const { stderr } = run(`v${version}`)
  assert.doesNotMatch(stderr, /package\.json|Cargo|publisher|not a version|\n\s+at /)
})

/** Copies what the script reads, with this version everywhere, whatever this repository has. */
function copy(t, wanted) {
  const folder = realpathSync(mkdtempSync(join(tmpdir(), 'check-release-')))
  t.after(() => rmSync(folder, { recursive: true }))
  const versions = {
    'package.json': /("version": ")[^"]+/,
    'Cargo.toml': /(^\[workspace\.package\]$[^[]*?^version = ")[^"]+/m,
    'Cargo.lock': /(^name = "deskpost[\w-]*"\nversion = ")[^"]+/gm,
  }
  for (const [path, pattern] of Object.entries(versions)) {
    const text = readFileSync(join(root, path), 'utf8')
    writeFileSync(join(folder, path), text.replace(pattern, `$1${wanted}`))
  }
  cpSync(join(root, 'src-tauri/tauri.conf.json'), join(folder, 'src-tauri/tauri.conf.json'))
  cpSync(join(root, '.github/scripts'), join(folder, '.github/scripts'), { recursive: true })
  mkdirSync(join(folder, '.github/workflows'))
  writeFileSync(join(folder, '.github/workflows/release.yml'), 'jobs:\n  feed:\n')
  writeFileSync(join(folder, 'CHANGELOG.md'), `## ${wanted}\n\n- Made up for this test\n`)
  return folder
}

test('a copy of this repository with notes, a Team ID and the job feed is ready', (t) => {
  const folder = copy(t, '7.8.9')
  assert.match(
    run('v7.8.9', { folder }).stderr,
    /^Set the repository variable APPLE_TEAM_ID[^\n]+\n$/,
  )
  const { status, stdout, stderr } = run('v7.8.9', { folder, env: { APPLE_TEAM_ID: 'ABCDE12345' } })
  assert.equal(stderr, '')
  assert.equal(stdout, 'v7.8.9 is ready to build.\n')
  assert.equal(status, 0)
})

test('a copy of this repository as a prerelease is ready without a Team ID', (t) => {
  const { status, stdout, stderr } = run('v7.8.9-rc.1', { folder: copy(t, '7.8.9-rc.1') })
  assert.equal(stderr, '')
  assert.equal(stdout, 'v7.8.9-rc.1 is ready to build.\n')
  assert.equal(status, 0)
})

test('fails for another version, and marks the problem as an error in CI', () => {
  const local = run('v999.0.0')
  assert.equal(local.status, 1)
  assert.match(local.stderr, /^package\.json has version/)
  assert.match(
    run('v999.0.0', { env: { CI: 'true' } }).stderr,
    /^::error::package\.json has version/,
  )
})
