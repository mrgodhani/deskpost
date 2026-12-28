// Reads the release workflow as text, because CI installs no packages for these tests.
import assert from 'node:assert/strict'
import { existsSync, readdirSync, readFileSync } from 'node:fs'
import { test } from 'node:test'

const scripts = new URL('./', import.meta.url)
const workflow = readFileSync(new URL('../workflows/release.yml', import.meta.url), 'utf8')

/** The lines of one job, without the jobs around it. */
function job(name) {
  const [, jobs] = workflow.split(/^jobs:$/m)
  const found = jobs.split(/^(?= {2}[\w-]+:$)/m).find((text) => text.startsWith(`  ${name}:\n`))
  assert.ok(found, `release.yml has no job "${name}"`)
  return found
}

test('every script has a test beside it, because coverage does not notice a missing one', () => {
  const untested = readdirSync(scripts)
    .filter((file) => file.endsWith('.mjs') && !file.endsWith('.test.mjs'))
    .filter((file) => !existsSync(new URL(file.replace(/\.mjs$/, '.test.mjs'), scripts)))
  assert.deepEqual(untested, [])
})

test('windows builds other people’s code, so it stays out of the environment with the secrets', () => {
  assert.doesNotMatch(job('windows'), /^ {4}environment:/m)
  assert.doesNotMatch(job('windows'), /\bsecrets\b/)
})
