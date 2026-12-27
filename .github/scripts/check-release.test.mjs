// Run with: node --test .github/scripts/check-release.test.mjs
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { problems } from './check-release.mjs'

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
