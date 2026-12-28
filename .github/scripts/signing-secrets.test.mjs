import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'

const script = fileURLToPath(new URL('signing-secrets.sh', import.meta.url))
const names = [
  'APPLE_CERTIFICATE',
  'APPLE_CERTIFICATE_PASSWORD',
  'APPLE_SIGNING_IDENTITY',
  'APPLE_API_ISSUER',
  'APPLE_API_KEY',
  'APPLE_API_KEY_BASE64',
]
const all = Object.fromEntries(names.map((name) => [name, `value of ${name}`]))
// GitHub passes a missing secret as empty text.
const none = Object.fromEntries(names.map((name) => [name, '']))

/** Starts the script as the workflow does, for a tag and a set of secrets. */
function run(tag, secrets) {
  const folder = mkdtempSync(join(tmpdir(), 'signing-secrets-'))
  try {
    const output = join(folder, 'output')
    writeFileSync(output, '')
    const { status, stdout, stderr } = spawnSync(script, ['macOS', ...names], {
      encoding: 'utf8',
      env: { PATH: process.env.PATH, GITHUB_OUTPUT: output, GITHUB_REF_NAME: tag, ...secrets },
    })
    return { status, log: stdout + stderr, output: readFileSync(output, 'utf8') }
  } finally {
    rmSync(folder, { recursive: true })
  }
}

test('goes on to sign when every secret is there, and prints none of them', () => {
  for (const tag of ['v1.2.0', 'v1.2.0-rc.1']) {
    assert.deepEqual(run(tag, all), { status: 0, log: '', output: 'available=true\n' })
  }
})

test('a stable release fails without secrets, and names all of them', () => {
  const { status, log, output } = run('v1.2.0', none)
  assert.equal(status, 1)
  assert.match(log, /^::error /)
  for (const name of names) assert.match(log, new RegExp(`\\b${name}\\b`))
  assert.equal(output, '')
})

test('without a tag to look at, nothing is taken for a pre-release', () => {
  assert.equal(run('', none).status, 1)
})

test('a pre-release goes on without secrets, with a warning', () => {
  const { status, log, output } = run('v1.2.0-rc.1', none)
  assert.equal(status, 0)
  assert.match(log, /^::warning /)
  assert.equal(output, 'available=false\n')
})

test('some of the secrets are an error for every release', () => {
  for (const tag of ['v1.2.0', 'v1.2.0-rc.1']) {
    const { status, log, output } = run(tag, { ...all, APPLE_API_KEY: '' })
    assert.equal(status, 1)
    assert.match(log, /^::error .*Missing: APPLE_API_KEY\./)
    assert.doesNotMatch(log, /value of/)
    assert.equal(output, '')
  }
})
