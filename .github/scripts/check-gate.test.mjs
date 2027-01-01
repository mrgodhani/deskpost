// Run with: node --test .github/scripts/check-gate.test.mjs
import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { delimiter, join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { gate } from './check-gate.mjs'

const script = fileURLToPath(new URL('check-gate.mjs', import.meta.url))

// Answers from a file, by address. Null stands for "not found", a text for another failure.
const standIn = `#!/usr/bin/env node
const { readFileSync } = require('node:fs')
const [command, path] = process.argv.slice(2)
const answers = JSON.parse(readFileSync(process.env.GH_ANSWERS, 'utf8'))
const place = path.replace('repos/{owner}/{repo}', '')
const any = place.replace(/^(.environments.)[^/]+/, '$1*')
const known = place in answers ? answers[place] : answers[any]
const answer = command === 'api' ? known : 'HTTP 400'
if (answer === null || answer === undefined) console.error('gh: Not Found (HTTP 404)')
if (typeof answer === 'string') console.error('gh: ' + answer)
if (!answer || typeof answer === 'string') process.exit(1)
console.log(JSON.stringify(answer))
`

const reviewer = { type: 'required_reviewers', reviewers: [{ type: 'User', reviewer: { id: 1 } }] }
const environment = (overrides = {}) => ({
  can_admins_bypass: false,
  protection_rules: [reviewer, { type: 'branch_policy' }],
  ...overrides,
})
const policies = (...branch_policies) => ({
  total_count: branch_policies.length,
  branch_policies,
})
const tags = { name: 'v*', type: 'tag' }
const LIMITS = '/environments/*/deployment-branch-policies'

/** A repository with v1.2.0 and v1.2.0-rc.1 on main, and v2.0.0 and v2.0.0-rc.1 beside it. */
function setUp(t, answers = {}) {
  const root = mkdtempSync(join(tmpdir(), 'check-gate-'))
  const path = process.env.PATH
  t.after(() => {
    process.env.PATH = path
    delete process.env.GH_ANSWERS
    rmSync(root, { recursive: true })
  })
  writeFileSync(join(root, 'gh'), standIn, { mode: 0o755 })
  process.env.PATH = `${root}${delimiter}${path}`
  process.env.GH_ANSWERS = join(root, 'answers.json')
  const good = {
    '': { private: false, full_name: 'mrgodhani/deskpost' },
    '/environments/*': environment(),
    [LIMITS]: policies(tags),
  }
  writeFileSync(process.env.GH_ANSWERS, JSON.stringify({ ...good, ...answers }))

  const env = { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_SYSTEM: '/dev/null' }
  const git = (...args) => execFileSync('git', args, { cwd: root, env, stdio: 'pipe' })
  const commit = (message) =>
    git(
      '-c',
      'user.name=Test',
      '-c',
      'user.email=t@example.com',
      'commit',
      '--allow-empty',
      '-m',
      message,
    )
  git('init', '--initial-branch=main')
  commit('one')
  git('tag', 'v1.2.0')
  git('tag', 'v1.2.0-rc.1')
  commit('two')
  git('update-ref', 'refs/remotes/origin/main', 'HEAD')
  git('switch', '-c', 'release/v2.0.0')
  commit('three')
  git('tag', 'v2.0.0')
  git('tag', 'v2.0.0-rc.1')

  const run = (tag) => {
    const options = { cwd: root, encoding: 'utf8', env: { ...env, CI: 'true' } }
    return spawnSync(process.execPath, [script, tag], options)
  }
  return { git, run }
}

test('a tag on main passes behind a complete gate', (t) => {
  const { run } = setUp(t)
  for (const tag of ['v1.2.0', 'v1.2.0-rc.1']) {
    const { status, stdout, stderr } = run(tag)
    assert.equal(stderr, '')
    assert.equal(stdout, `${tag} may be built.\n`)
    assert.equal(status, 0)
  }
})

test('a stable tag beside main stops, a pre-release passes', (t) => {
  const { git, run } = setUp(t)
  const stable = run('v2.0.0')
  assert.equal(stable.status, 1)
  assert.match(stable.stderr, /^::error::v2\.0\.0 is not on main\./)
  assert.equal(run('v2.0.0-rc.1').status, 0)

  git('update-ref', '-d', 'refs/remotes/origin/main')
  const unknown = run('v1.2.0')
  assert.equal(unknown.status, 1)
  assert.match(unknown.stderr, /^::error::Git cannot tell whether v1\.2\.0 is on main/)
})

test('a tag that is not a version stops', (t) => {
  const { status, stderr } = setUp(t).run('vnext')
  assert.equal(status, 1)
  assert.match(stderr, /"vnext" is not a version/)
})

test('a gap in the gate stops a stable tag and only warns for a pre-release', async (t) => {
  const branch = { name: 'v*', type: 'branch' }
  const noReviewers = { type: 'required_reviewers', reviewers: [] }
  const cases = {
    'private repository': [
      { '': { private: true, full_name: 'mrgodhani/deskpost' } },
      /repository is private/,
    ],
    'a repository with another name': [
      { '': { private: false, full_name: 'mrgodhani/other' } },
      /expects its releases at \S+\/deskpost, and this is \S+\/other\./,
    ],
    'missing environment': [{ '/environments/*': null }, /"release" does not exist/],
    'no reviewer': [
      { '/environments/*': environment({ protection_rules: [{ type: 'branch_policy' }] }) },
      /"release" has no required reviewer/,
    ],
    'an empty list of reviewers': [
      { '/environments/*': environment({ protection_rules: [noReviewers] }) },
      /"release" has no required reviewer/,
    ],
    'no limit': [{ [LIMITS]: null }, /"release" must allow only tags named v\*/],
    'a branch allowed': [{ [LIMITS]: policies(tags, branch) }, /must allow only tags named v\*/],
    'a branch instead of tags': [{ [LIMITS]: policies(branch) }, /must allow only tags named v\*/],
    'all tags allowed': [{ [LIMITS]: policies({ name: '*', type: 'tag' }) }, /must allow only/],
    'nothing allowed': [{ [LIMITS]: policies() }, /must allow only/],
    'GitHub not answering about the repository': [{ '': 'HTTP 503' }, /HTTP 503/],
    'GitHub not answering about environments': [{ '/environments/*': 'HTTP 403' }, /HTTP 403/],
    'GitHub not answering about limits': [{ [LIMITS]: 'HTTP 503' }, /HTTP 503/],
  }
  for (const [name, [answers, reason]] of Object.entries(cases)) {
    await t.test(name, (t) => {
      const { run } = setUp(t, answers)
      const stable = run('v1.2.0')
      assert.equal(stable.status, 1)
      assert.match(stable.stderr, /^::error::/)
      assert.match(stable.stderr, reason)
      const trial = run('v1.2.0-rc.1')
      assert.equal(trial.status, 0)
      assert.match(trial.stderr, /^::warning::/)
      assert.match(trial.stderr, reason)
      assert.doesNotMatch(trial.stderr, /::error::/)
    })
  }
})

test('administrators who can skip the approval give a warning, never an error', (t) => {
  const { run } = setUp(t, { '/environments/*': environment({ can_admins_bypass: true }) })
  for (const tag of ['v1.2.0', 'v1.2.0-rc.1']) {
    const { status, stderr } = run(tag)
    assert.equal(status, 0)
    assert.match(stderr, /^::warning::Administrators can skip the approval of "release"/)
    assert.doesNotMatch(stderr, /::error::/)
  }
})

test('asks for the environment of the update key once the job feed exists', (t) => {
  setUp(t, { '/environments/update-key': null })
  assert.deepEqual(gate('jobs:\n  check:\n').problems, [])
  const { problems } = gate('jobs:\n  check:\n  feed:\n')
  assert.equal(problems.length, 1)
  assert.match(problems[0], /"update-key" does not exist/)
})
