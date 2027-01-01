// Runs the real script in a temporary repository, with a stand-in for GitHub.
// Run with: node --test .github/scripts/tag-release.test.mjs
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { cpSync, existsSync, readFileSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { project } from './testing/stand-ins.mjs'

const root = fileURLToPath(new URL('../../', import.meta.url))
const ci = readFileSync(join(root, '.github/workflows/ci.yml'), 'utf8')

// Answers as GitHub does when everything is set up. `tags.json` has the tags that exist.
const GH = `
case "$*" in
  *matching-refs*) cat "$project/tags.json" ;;
  *deployment-branch-policies*) echo '{"branch_policies":[{"type":"tag","name":"v*"}]}' ;;
  *environments/*) cat "$project/environment.json" ;;
  'api repos/{owner}/{repo}') echo '{"private":false}' ;;
  'workflow run'*) [ ! -e "$project/busy" ] || { echo 'HTTP 500' >&2; exit 1; } ;;
esac`
const GUARDED = {
  can_admins_bypass: false,
  protection_rules: [{ type: 'required_reviewers', reviewers: [{}] }],
}

/** A repository where the last push went from one version to another. */
function repository(t, { from = '1.1.0', to = '1.2.0', notes = '- Search is faster' } = {}) {
  const made = project(t, { programs: { gh: GH } })
  const { folder, env, write, calls } = made
  cpSync(join(root, '.github'), join(folder, '.github'), { recursive: true })
  const git = (...args) => {
    const identity = ['-c', 'user.name=A', '-c', 'user.email=a@example.com']
    const options = {
      cwd: folder,
      encoding: 'utf8',
      env: { ...env, GIT_CONFIG_GLOBAL: '/dev/null' },
    }
    const { status, stdout, stderr } = spawnSync('git', [...identity, ...args], options)
    assert.equal(status, 0, stderr)
    return stdout.trim()
  }
  const commit = (version) => {
    write('package.json', JSON.stringify({ version }))
    write('Cargo.toml', `[workspace.package]\nversion = "${version}"\n`)
    write('Cargo.lock', `[[package]]\nname = "sortwren"\nversion = "${version}"\n`)
    write('CHANGELOG.md', `# Changelog\n\n## ${version}\n\n${notes}\n`)
    git('add', 'package.json', 'Cargo.toml', 'Cargo.lock', 'CHANGELOG.md')
    git('commit', '--quiet', '--allow-empty', '-m', `chore: ${version}`)
    return git('rev-parse', 'HEAD')
  }
  write('src-tauri/tauri.conf.json', '{"productName":"Sortwren","bundle":{"publisher":"A"}}')
  write('tags.json', '[]')
  write('environment.json', JSON.stringify(GUARDED))
  git('init', '--quiet')
  const before = commit(from)
  const head = commit(to)
  return {
    ...made,
    head,
    tagged: (tag, sha) =>
      write('tags.json', JSON.stringify([{ ref: `refs/tags/${tag}`, object: { sha } }])),
    /** What would change something on GitHub. */
    changes: () => calls().filter((call) => /git\/refs|workflow run/.test(call)),
    start: (more = {}) =>
      spawnSync(process.execPath, [join(folder, '.github/scripts/tag-release.mjs'), before], {
        cwd: folder,
        encoding: 'utf8',
        env: { ...env, APPLE_TEAM_ID: 'ABCDE12345', ...more },
      }),
  }
}

const tagging = (head) =>
  `gh api repos/{owner}/{repo}/git/refs -f ref=refs/tags/v1.2.0 -f sha=${head}`
const starting = 'gh workflow run release.yml --ref v1.2.0'

test('tags the commit with the new version, then starts its release', (t) => {
  const repo = repository(t)
  const { status, stdout, stderr } = repo.start()
  assert.equal(stderr, '')
  assert.equal(status, 0)
  assert.match(stdout, /v1\.2\.0 is tagged/)
  assert.deepEqual(repo.changes(), [tagging(repo.head), starting])
})

test('does nothing for a push without a new version, or with a pre-release', (t) => {
  for (const [versions, said] of [
    [{ from: '1.2.0' }, /nothing to release/],
    [{ to: '1.2.0-rc.1' }, /by hand/],
  ]) {
    const repo = repository(t, versions)
    const { status, stdout } = repo.start()
    assert.equal(status, 0)
    assert.match(stdout, said)
    assert.deepEqual(repo.changes(), [])
  }
})

test('makes no tag when the release could not be built, and names every reason', (t) => {
  const repo = repository(t, { notes: '- <b>Bold' })
  repo.write('environment.json', '{}')
  const { status, stderr } = repo.start({ APPLE_TEAM_ID: '', CI: 'true' })
  assert.equal(status, 1)
  for (const reason of [
    /has HTML/,
    /APPLE_TEAM_ID/,
    /Nothing was tagged/,
    /no required reviewer/,
  ]) {
    assert.match(stderr, reason)
  }
  assert.ok(
    stderr
      .trim()
      .split('\n')
      .every((line) => /^::(error|warning)::/.test(line)),
    stderr,
  )
  assert.deepEqual(repo.changes(), [])
})

test('leaves a tag alone that is on another commit', (t) => {
  const repo = repository(t)
  repo.tagged('v1.2.0', '0'.repeat(40))
  const { status, stderr } = repo.start()
  assert.equal(status, 1)
  assert.match(stderr, /already the tag of another commit/)
  assert.deepEqual(repo.changes(), [])
})

test('a tag that only begins the same is another one', (t) => {
  const repo = repository(t)
  repo.tagged('v1.2.0-rc.1', '0'.repeat(40))
  assert.equal(repo.start().status, 0)
  assert.deepEqual(repo.changes(), [tagging(repo.head), starting])
})

test('goes on where it stopped when GitHub fails between the tag and the start', (t) => {
  const repo = repository(t)
  repo.write('busy', '')
  const first = repo.start()
  assert.equal(first.status, 1)
  assert.match(first.stderr, /gh workflow run failed/)
  repo.tagged('v1.2.0', repo.head)
  writeFileSync(join(repo.folder, 'calls.log'), '')
  repo.program(
    'bin/gh',
    GH.replace('[ ! -e "$project/busy" ] || { echo \'HTTP 500\' >&2; exit 1; }', ':'),
  )
  assert.equal(repo.start().status, 0)
  assert.deepEqual(repo.changes(), [starting])
})

test('says so when the commit before the push is not there', (t) => {
  const repo = repository(t)
  const script = join(repo.folder, '.github/scripts/tag-release.mjs')
  const options = { cwd: repo.folder, encoding: 'utf8', env: repo.env }
  const { status, stderr } = spawnSync(process.execPath, [script, '0'.repeat(40)], options)
  assert.equal(status, 1)
  assert.match(stderr, /^git show failed: /)
  assert.ok(existsSync(script))
})

const jobs = ci
  .split(/^jobs:$/m)[1]
  .split(/^(?= {2}[\w-]+:$)/m)
  .slice(1)
const nameOf = (job) => /^ {2}([\w-]+):/.exec(job)[1]

test('in CI, the release waits for every other job, and only a push to main starts it', () => {
  const release = jobs.find((job) => nameOf(job) === 'release')
  const needs = /^ {4}needs: \[(.*)\]$/m.exec(release)[1].split(', ')
  const others = jobs.map(nameOf).filter((name) => name !== 'release')
  assert.deepEqual(needs.toSorted(), others.toSorted())
  assert.match(release, /^ {4}if: github\.event_name == 'push'$/m)
  assert.match(ci, /^ {2}push:\n {4}branches: \[main\]$/m)
})

test('in CI, only the release may write, and it runs nothing but our script', () => {
  const release = jobs.find((job) => nameOf(job) === 'release')
  assert.deepEqual(release.match(/^.*: write$/gm), [
    '      contents: write',
    '      actions: write',
  ])
  assert.doesNotMatch(ci.replace(release, ''), /:\s*['"]?write\b|write-all/)
  assert.deepEqual(release.match(/^ *(?:- )?run: .*$/gm), [
    '        run: node .github/scripts/tag-release.mjs "$BEFORE"',
  ])
  const actions = [...release.matchAll(/\buses: ([^@]+)@[\da-f]{40} /g)].map(([, name]) => name)
  assert.deepEqual(actions, ['actions/checkout', 'actions/setup-node'])
  assert.equal(release.match(/\buses:/g).length, 2)
})
