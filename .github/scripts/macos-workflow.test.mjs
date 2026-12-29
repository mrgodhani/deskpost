// Reads the two Mac jobs of the release workflow as text, because CI installs no
// packages for these tests. They keep the secrets away from other people's code.
import assert from 'node:assert/strict'
import { readFileSync, readdirSync } from 'node:fs'
import { test } from 'node:test'
import { HELPER, PROGRAMS } from './macos-shared.mjs'

const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8')
const workflow = read('.github/workflows/release.yml')

/** The lines of one job, without comments and without the jobs around it. */
function job(name) {
  const [, jobs] = workflow.split(/^jobs:$/m)
  const found = jobs.split(/^(?= {2}[\w-]+:$)/m).find((text) => text.startsWith(`  ${name}:\n`))
  assert.ok(found, `release.yml has no job "${name}"`)
  return found.replace(/^ *#.*\n/gm, '')
}

const steps = (name) =>
  job(name)
    .split(/^ {4}steps:\n/m)[1]
    .split(/^(?= {6}- )/m)

/** The one step of the job that has this text. */
function step(name, text) {
  const found = steps(name).filter((step) => step.includes(text))
  assert.equal(found.length, 1, `${found.length} steps of ${name} have "${text}"`)
  return found[0]
}

const SECRETS = [
  'APPLE_CERTIFICATE',
  'APPLE_CERTIFICATE_PASSWORD',
  'APPLE_SIGNING_IDENTITY',
  'APPLE_API_ISSUER',
  'APPLE_API_KEY',
  'APPLE_API_KEY_BASE64',
]
const secretsOf = (text) =>
  [...text.matchAll(/^ +(\w+): \$\{\{ secrets\.(\w+) \}\}$/gm)].map(([, name, secret]) => {
    assert.equal(name, secret)
    return name
  })

test('the job that compiles has no environment and no secret', () => {
  const build = job('macos-build')
  assert.doesNotMatch(build, /environment|secrets|APPLE_/)
  assert.match(build, /^ {4}needs: check$/m)
  assert.match(build, /pnpm tauri build --target universal-apple-darwin --no-bundle$/m)
})

test('joins the helper for both kinds of Mac, which Tauri does only for the app', () => {
  const join = step('macos-build', 'name: Join the helper')
  for (const kind of ['aarch64', 'x86_64']) {
    assert.match(join, new RegExp(`^ +target/${kind}-apple-darwin/release/sortwren-mcp$`, 'm'))
  }
  assert.match(join, /^ +-output target\/universal-apple-darwin\/release\/sortwren-mcp$/m)
})

test('no secret is for the whole workflow or for a whole job', () => {
  assert.doesNotMatch(workflow.split(/^jobs:$/m)[0], /secrets/)
  assert.doesNotMatch(job('macos').split(/^ {4}steps:\n/m)[0], /secrets|APPLE_/)
})

test('hands over the program under a name that the draft does not collect', () => {
  const upload = step('macos-build', 'actions/upload-artifact@')
  const download = step('macos', 'actions/download-artifact@')
  const folder = 'target/universal-apple-darwin/release'
  assert.match(upload, /^ +name: macos-program$/m)
  // Both from one folder, so that each arrives under its bare name.
  const [, paths] = /^ +path: \|\n((?: +\S+\n)+)/m.exec(upload)
  assert.deepEqual(paths.trim().split(/\s+/), [`${folder}/sortwren`, `${folder}/sortwren-mcp`])
  assert.match(upload, /^ +if-no-files-found: error$/m)
  assert.match(upload, /^ +retention-days: \d+$/m)
  assert.match(download, /^ +name: macos-program$/m)
  assert.match(download, new RegExp(`^ +path: ${folder}$`, 'm'))
  assert.match(job('macos'), /^ {4}needs: macos-build$/m)
})

test('hands over every program of the package, the helper too', () => {
  const upload = step('macos-build', 'actions/upload-artifact@')
  const [, name] = /^name = "(.+)"$/m.exec(read('src-tauri/Cargo.toml'))
  const others = readdirSync(new URL('../../src-tauri/src/bin', import.meta.url))
    .filter((file) => file.endsWith('.rs'))
    .map((file) => file.slice(0, -3))
  assert.deepEqual(PROGRAMS, [name, ...others])
  assert.deepEqual(others, [HELPER])
  for (const program of PROGRAMS) {
    assert.match(upload, new RegExp(`^ +target/universal-apple-darwin/release/${program}$`, 'm'))
  }
})

test('the job that signs builds nothing and runs no install script', () => {
  const sign = job('macos')
  assert.match(sign, /^ {4}environment: release$/m)
  assert.doesNotMatch(sign, /tauri build|cargo|rust|actions\/frontend|pnpm (run|build|notices)/i)
  const installs = sign.match(/^.*\b(?:install|npx|npm|dlx|exec)\b.*$/gm)
  assert.deepEqual(installs, ['      - run: pnpm install --frozen-lockfile --ignore-scripts'])
})

test('neither job uses a cache', () => {
  for (const name of ['macos-build', 'macos']) {
    const caches = job(name).match(/^.*cache.*$/gim) ?? []
    for (const line of caches) assert.match(line, /^ +(package-manager-cache: false|cache: '')$/)
  }
  assert.match(step('macos-build', './.github/actions/frontend'), /^ +cache: ''$/m)
  assert.match(step('macos', 'actions/setup-node@'), /package-manager-cache: false/)
})

test('looks for the secrets right after the checkout', () => {
  const [checkout, look] = steps('macos')
  assert.match(checkout, /actions\/checkout@/)
  assert.match(checkout, /persist-credentials: false/)
  assert.match(look, /^ +id: signing$/m)
  assert.match(look, /signing-secrets\.sh macOS/)
  const [, names] = look.split('signing-secrets.sh macOS')
  assert.deepEqual(names.trim().split(/\s+/), SECRETS)
})

test('only three steps get secrets, each only those it needs', () => {
  const withSecrets = steps('macos').filter((step) => /\$\{\{[^}]*secrets/.test(step))
  assert.equal(withSecrets.length, 3)
  assert.deepEqual(secretsOf(step('macos', 'signing-secrets.sh')), SECRETS)
  assert.deepEqual(secretsOf(step('macos', 'macos-certificate.mjs')), SECRETS.slice(0, 3))
  assert.deepEqual(secretsOf(step('macos', 'macos-bundle.mjs')), SECRETS)
  // Also counts access in another form, such as toJSON(secrets).
  assert.equal(job('macos').match(/\$\{\{[^}]*secrets[^}]*\}\}/g).length, 6 + 3 + 6)
})

test('only the steps that compare the team get the Team ID', () => {
  const withTeam = steps('macos').filter((step) => step.includes('APPLE_TEAM_ID'))
  assert.equal(withTeam.length, 2)
  for (const script of ['macos-certificate.mjs', 'macos-check.mjs']) {
    assert.match(step('macos', script), /^ +APPLE_TEAM_ID: \$\{\{ vars\.APPLE_TEAM_ID \}\}$/m)
  }
})

test('checks the finished files last, and uploads nothing unchecked', () => {
  const order = [
    'signing-secrets.sh',
    'macos-certificate.mjs',
    'macos-bundle.mjs',
    'macos-archive.mjs',
    'macos-check.mjs out/*',
    'actions/upload-artifact@',
  ].map((text) => steps('macos').indexOf(step('macos', text)))
  assert.deepEqual(
    order,
    order.toSorted((one, other) => one - other),
  )
  assert.deepEqual(order.slice(-2), [steps('macos').length - 2, steps('macos').length - 1])
  const upload = steps('macos').at(-1)
  assert.match(upload, /^ +name: release-macos$/m)
  assert.match(upload, /^ +path: out\/\*$/m)
  assert.doesNotMatch(job('macos'), /continue-on-error|always\(\)|cancelled\(\)|failure\(\)/)
})

test('only the certificate is left out without secrets', () => {
  const conditions = steps('macos').filter((step) => /^ +(- )?if:/m.test(step))
  assert.deepEqual(conditions, [step('macos', 'macos-certificate.mjs')])
  assert.match(conditions[0], /^ +if: steps\.signing\.outputs\.available == 'true'$/m)
})

test('waits longer than Apple may take', () => {
  assert.match(job('macos'), /^ {4}timeout-minutes: 210$/m)
})

test('no text from GitHub becomes part of a command', () => {
  for (const name of ['macos-build', 'macos']) {
    for (const line of job(name)
      .split('\n')
      .filter((line) => line.includes('${{'))) {
      assert.match(line, /^ +\w+: \$\{\{ [\w.]+ \}\}$/)
    }
  }
})

test('Tauri runs no command while it packs, and makes no update file of its own', () => {
  // Tauri merges a file for macOS, such as tauri.macos.conf.json, by itself.
  const files = readdirSync(new URL('../../src-tauri', import.meta.url))
    .filter((file) => /^tauri\..*(json5?|toml)$/i.test(file))
    .filter((file) => !/\.(windows|linux|android|ios)\./.test(file))
  assert.ok(files.includes('tauri.conf.json'))
  for (const file of files) {
    const config = read(`src-tauri/${file}`)
    assert.doesNotMatch(config, /before-?bundle-?command|create-?updater-?artifacts/i, file)
  }
})

test('a release never gets the configuration of a rehearsal', () => {
  // Tauri also takes it as "-c", and from this variable. A command can go on in the next line,
  // so no command here may have a "-c". The one word let through is lipo's "-create".
  const another = /--config|TAURI_CONFIG|\s-c(?!reate\s)/
  for (const command of [
    'pnpm tauri build --config a.json',
    'pnpm tauri build -c a.json',
    '>-\n          pnpm tauri build --no-bundle\n          -c a.json',
    'pnpm tauri build -ca.json',
  ]) {
    assert.match(command, another)
  }
  assert.doesNotMatch(workflow, another)
})

test('docs/release.md names each value to set, and builds by hand with the same scripts', () => {
  const docs = read('docs/release.md')
  for (const name of [...SECRETS, 'APPLE_TEAM_ID']) assert.ok(docs.includes(`\`${name}\``), name)

  const byHand = docs.split(/^### Build by hand$/m)[1].split(/^\*\*Windows\*\*/m)[0]
  const commands = (text) => text.match(/(?:pnpm tauri build|node \.github\/scripts\/macos-).*$/gm)
  const certificate = 'node .github/scripts/macos-certificate.mjs'
  assert.deepEqual(
    commands(byHand),
    commands(job('macos-build') + job('macos')).filter((command) => command !== certificate),
  )
})
