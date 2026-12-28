// Run with: node --test .github/scripts/check-release.test.mjs
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { problems } from './check-release.mjs'

/** Starts the script as the workflow does, on the files of this repository. */
const run = (tag, env = {}) =>
  spawnSync(process.execPath, [fileURLToPath(new URL('check-release.mjs', import.meta.url)), tag], {
    encoding: 'utf8',
    env: { ...process.env, CI: '', ...env },
  })
const { version } = JSON.parse(
  readFileSync(new URL('../../package.json', import.meta.url), 'utf8'),
)

const input = (overrides = {}) => ({
  tag: 'v1.2.0',
  packageJson: '{"version":"1.2.0"}',
  cargoToml:
    '[workspace]\nmembers = []\n\n[workspace.package]\nedition = "2024"\nversion = "1.2.0"\n',
  tauriConfig: '{"productName":"Sortwren","bundle":{"publisher":"Example Ltd"}}',
  ...overrides,
})

test('accepts matching versions and a real publisher', () => {
  assert.deepEqual(problems(input()), [])
})

test('accepts a prerelease', () => {
  const version = '1.2.0-beta.1'
  const cargoToml = `[workspace.package]\nversion = "${version}"\n`
  assert.deepEqual(
    problems(input({ tag: `v${version}`, packageJson: `{"version":"${version}"}`, cargoToml })),
    [],
  )
})

test('rejects a tag that is not a version', () => {
  assert.match(problems(input({ tag: 'latest' }))[0], /not a version/)
  assert.match(problems(input({ tag: undefined }))[0], /not a version/)
})

test('names each file whose version differs from the tag', () => {
  const found = problems(input({ tag: 'v1.3.0' }))
  assert.equal(found.length, 2)
  assert.match(found[0], /package\.json/)
  assert.match(found[1], /Cargo\.toml/)
})

test('does not take a dependency version for the workspace version', () => {
  const cargoToml = '[workspace.package]\nedition = "2024"\n\n[dependencies.x]\nversion = "1.2.0"\n'
  assert.match(problems(input({ cargoToml }))[0], /missing/)
})

test('rejects a missing, placeholder or product-name publisher', () => {
  for (const publisher of ['""', '"REPLACE ME: legal publisher name"', '"Sortwren"']) {
    const tauriConfig = `{"productName":"Sortwren","bundle":{"publisher":${publisher}}}`
    assert.equal(problems(input({ tauriConfig })).length, 1, publisher)
  }
})

test('this repository is ready for its own version', () => {
  const { status, stdout, stderr } = run(`v${version}`)
  assert.equal(stderr, '')
  assert.equal(stdout, `v${version} is ready to build.\n`)
  assert.equal(status, 0)
})

test('fails for another version, and marks the problem as an error in CI', () => {
  const local = run('v999.0.0')
  assert.equal(local.status, 1)
  assert.match(local.stderr, /^package\.json has version/)
  assert.match(run('v999.0.0', { CI: 'true' }).stderr, /^::error::package\.json has version/)
})
