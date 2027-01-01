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

/** What the steps of a job run, each with its whole block. */
function runs(name) {
  const lines = job(name).split('\n')
  return lines.flatMap((line, start) => {
    const key = /^ *(?:- )?(?=run:)/.exec(line)?.[0].length
    if (key === undefined) return []
    const length = lines.slice(start + 1).findIndex((next) => /\S/.test(next.slice(0, key + 1)))
    return [lines.slice(start, length < 0 ? undefined : start + 1 + length).join('\n')]
  })
}

const steps = (name) =>
  job(name)
    .split(/^ {4}steps:\n/m)[1]
    .split(/^(?= {6}- )/m)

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

test('draft waits for every build, also when a pre-release skips the job feed', () => {
  const needs = /^ {4}needs: \[(.*)\]$/m.exec(job('draft'))?.[1].split(', ')
  assert.deepEqual(needs.toSorted(), ['feed', 'linux', 'macos', 'snap', 'windows'])
  assert.match(job('draft'), /^ {4}if: \$\{\{ !failure\(\) && !cancelled\(\) \}\}$/m)
})

test('only draft may write, and only releases', () => {
  const writes = /^.*(?::\s*['"]?write\b|write-all).*$/gm
  assert.deepEqual(job('draft').match(writes), ['      contents: write'])
  assert.equal(workflow.replace(job('draft'), '').match(writes), null)
  // Without this, the settings of the repository would decide.
  assert.match(workflow, /^permissions:\n {2}contents: read$/m)
})

test('feed waits for every build and for an approval, and leaves out a pre-release', () => {
  const feed = job('feed')
  assert.match(feed, /^ {4}needs: \[macos, windows, linux, snap\]$/m)
  assert.match(feed, /^ {4}environment: update-key$/m)
  assert.deepEqual(feed.match(/^.*\bif:.*$/gm), ["    if: ${{ !contains(github.ref_name, '-') }}"])
})

test('only the step that signs gets the update key', () => {
  const [sign, ...others] = steps('feed').filter((step) => /\bsecrets\b/.test(step))
  assert.deepEqual(others, [])
  assert.match(sign, /tauri signer sign/)
  for (const name of ['TAURI_SIGNING_PRIVATE_KEY', 'TAURI_SIGNING_PRIVATE_KEY_PASSWORD']) {
    assert.ok(sign.includes(`\n          ${name}: \${{ secrets.${name} }}\n`), name)
  }
  // Also counts access in another form, such as toJSON(secrets).
  assert.equal(job('feed').match(/\bsecrets\b/g).length, 2)
  assert.doesNotMatch(workflow.replace(job('feed'), ''), /TAURI_SIGNING|update-key/)
})

test('feed runs nothing but Tauri’s signer and our script: no project packages', () => {
  const commands = runs('feed').map((run) => run.replace(/\s+/g, ' ').trim())
  assert.deepEqual(commands, [
    '- run: pnpm --dir .github/update-tools install --frozen-lockfile --ignore-scripts --ignore-workspace',
    'run: | ' +
      ': "${TAURI_SIGNING_PRIVATE_KEY:?is missing in the environment update-key}" ' +
      ': "${TAURI_SIGNING_PRIVATE_KEY_PASSWORD:?is missing in the environment update-key}" ' +
      'version=${GITHUB_REF_NAME#v} ' +
      '.github/update-tools/node_modules/.bin/tauri signer sign --app-version "$version" ' +
      '"files/Deskpost_${version}_universal.app.tar.gz"',
    'run: node .github/scripts/feed.mjs "$GITHUB_REF_NAME" files',
  ])
  const actions = [...job('feed').matchAll(/\buses: (\S+)/g)].map(([, action]) => action)
  for (const action of actions) assert.match(action, /@[\da-f]{40}$/)
  assert.deepEqual(
    actions.map((action) => action.split('@')[0]),
    [
      'actions/checkout',
      'pnpm/action-setup',
      'actions/setup-node',
      'actions/download-artifact',
      'actions/upload-artifact',
    ],
  )
  // pnpm/action-setup would install the packages of the project with this.
  assert.doesNotMatch(job('feed'), /run_install/)
})

test('feed uses no cache', () => {
  assert.deepEqual(job('feed').match(/^ *(?![ #]).*cache.*$/gim), [
    '          package-manager-cache: false',
  ])
})

test('feed and draft get every file that macos and linux made, side by side', () => {
  for (const name of ['macos', 'linux']) {
    const upload = steps(name).at(-1)
    assert.match(upload, new RegExp(`^ +name: release-${name}\n +path: out/\\*$`, 'm'))
  }
  const [feed, draft] = ['feed', 'draft'].map((name) =>
    steps(name).find((step) => step.includes('actions/download-artifact@')),
  )
  assert.equal(feed, draft)
  assert.match(feed, /^ +pattern: release-\*\n +path: files\n +merge-multiple: true$/m)
})

test('feed hands over only latest.json, at the end', () => {
  const uploads = steps('feed').filter((step) => step.includes('actions/upload-artifact@'))
  assert.deepEqual(uploads, [steps('feed').at(-1)])
  const [, settings] = uploads[0].split(/^ {8}with:\n/m)
  assert.equal(
    settings.trimEnd(),
    '          name: release-feed\n' +
      '          path: files/latest.json\n' +
      '          if-no-files-found: error',
  )
})

test('draft builds nothing: no project packages and no cache', () => {
  const draft = job('draft')
  assert.doesNotMatch(draft, /pnpm|npm |npx|yarn|corepack|cargo|actions\/frontend/)
  assert.doesNotMatch(draft, /actions\/cache|rust-cache|^ *cache:/m)
  assert.match(draft, /package-manager-cache: false/)
})

test('no text from GitHub becomes part of a command in check, feed or draft', () => {
  for (const name of ['check', 'feed', 'draft']) {
    assert.ok(runs(name).length > 0)
    for (const run of runs(name)) assert.doesNotMatch(run, /\$\{\{/)
  }
})

test('check looks at the release and at the gate, with the history and rights it needs', () => {
  const check = job('check')
  assert.match(check, /node \.github\/scripts\/check-release\.mjs "\$GITHUB_REF_NAME"/)
  assert.match(check, /node \.github\/scripts\/check-gate\.mjs "\$GITHUB_REF_NAME"/)
  assert.match(check, /^ +fetch-depth: 0$/m)
  assert.match(
    check,
    /^ {4}permissions:\n {6}contents: read\n(?: {6}#.*\n)* {6}actions: read\n {4}\w/m,
  )
})

test('the scripts get what they ask for from their step', () => {
  const step = (name, script) =>
    job(name)
      .split(/^ {6}- /m)
      .find((text) => text.includes(`${script}.mjs`)) ?? ''
  const team = /^ {10}APPLE_TEAM_ID: \$\{\{ vars\.APPLE_TEAM_ID \}\}$/m
  assert.match(step('check', 'check-release'), team)
  for (const asking of [step('check', 'check-gate'), step('draft', 'draft-release')]) {
    assert.match(asking, /^ {10}GH_TOKEN: \$\{\{ github\.token \}\}$/m)
    assert.match(asking, /^ {10}GH_REPO: \$\{\{ github\.repository \}\}$/m)
  }
})

test('check names the faults of both scripts in one run, and still fails', () => {
  const [, gate] = job('check').split('- name: Check the approval gate\n')
  assert.match(gate, /^ {8}if: \$\{\{ !cancelled\(\) \}\}$/m)
  // This would turn a failed step into a passing job.
  assert.doesNotMatch(workflow, /continue-on-error/)
})

test('the notes go from file to file, never into the log or an argument', () => {
  const commands = runs('draft').join('\n').split('\n')
  const about = commands.filter((line) => /notes/i.test(line)).map((line) => line.trim())
  assert.deepEqual(about, [
    'node .github/scripts/release-notes.mjs "$GITHUB_REF_NAME" > "$RUNNER_TEMP/notes.md"',
    'node .github/scripts/draft-release.mjs "$GITHUB_REF_NAME" files "$RUNNER_TEMP/notes.md"',
  ])
})

test('docs/release.md names everything that has to be set up on GitHub', () => {
  const guide = readFileSync(new URL('../../docs/release.md', import.meta.url), 'utf8')
  const settings = [...workflow.matchAll(/\b(?:vars|secrets)\.([A-Z_\d]+)\b/g)].map(
    ([, name]) => name,
  )
  const environments = [...workflow.matchAll(/^ {4}environment: (\S+)$/gm)].map(([, name]) => name)
  assert.ok(settings.length > 0 && environments.length > 0)
  const missing = [...settings, ...environments].filter((name) => !guide.includes(`\`${name}\``))
  assert.deepEqual([...new Set(missing)], [])
})

test('release.yml starts for a tag only: pushed by a person, or named by ci.yml', () => {
  const [, triggers] = /^on:\n([^]*?)^permissions:/m.exec(workflow)
  const lines = triggers.split('\n').filter((line) => line.trim() && !line.includes('#'))
  assert.deepEqual(lines, ['  push:', "    tags: ['v*']", '  workflow_dispatch:'])
})
