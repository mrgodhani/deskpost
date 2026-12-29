// Run with: node --test .github/scripts/macos-bundle.test.mjs
import assert from 'node:assert/strict'
import { chmodSync, existsSync, readdirSync, readFileSync, rmSync, statSync } from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'
import { bundle, credentialProblems, submission, tauriEnvironment } from './macos-bundle.mjs'
import { project, running, until } from './testing/stand-ins.mjs'

const ID = '2efe2717-52ef-43a5-96dc-0797e4ca1041'
const KEY = '-----BEGIN PRIVATE KEY-----\nsynthetic\n-----END PRIVATE KEY-----\n'
const PROGRAM = 'target/universal-apple-darwin/release/sortwren'
const HELPER = `${PROGRAM}-mcp`
const answer = (status) => JSON.stringify({ id: ID, status, message: 'Processing complete' })
const secrets = {
  APPLE_CERTIFICATE: 'c3ludGhldGlj',
  APPLE_CERTIFICATE_PASSWORD: 'synthetic password',
  APPLE_SIGNING_IDENTITY: 'Developer ID Application: Example Ltd (ABCDE12345)',
  APPLE_API_ISSUER: '57246542-96fe-1a63-e053-0824d011072a',
  APPLE_API_KEY: 'ABCDEFGHIJ',
  APPLE_API_KEY_BASE64: Buffer.from(KEY).toString('base64'),
}

/** Tauri's image, and what reached Tauri. */
const TAURI = `
env > "$project/tauri.env"
[ -z "$APPLE_API_KEY_PATH" ] || { cp "$APPLE_API_KEY_PATH" "$project/seen.p8"
  ls -l "$APPLE_API_KEY_PATH" | cut -c 1-10 > "$project/seen.mode"; }
[ -x ${PROGRAM} ] || { echo 'not executable' >&2; exit 1; }
[ -x ${HELPER} ] || { echo 'helper not executable' >&2; exit 1; }
mkdir -p target/universal-apple-darwin/release/bundle/dmg
echo image > target/universal-apple-darwin/release/bundle/dmg/Sortwren_1.2.0_universal.dmg`

/** A folder with the compiled programs, as they come out of GitHub's artifact. */
function compiled(t, { submit = `echo '${answer('Accepted')}'`, log = 'echo "{}"', ...more } = {}) {
  const made = project(t, {
    programs: {
      notarytool: `case $1 in submit) ${submit};; log) ${log};; esac`,
      stapler: more.stapler ?? 'echo "The staple and validate action worked!"',
    },
  })
  made.program('node_modules/.bin/tauri', more.tauri ?? TAURI)
  for (const program of [PROGRAM, HELPER]) chmodSync(made.write(program, 'program'), 0o644)
  const out = join(made.folder, 'out')
  return {
    ...made,
    out: () => (existsSync(out) ? readdirSync(out) : []),
    left: () => readdirSync(join(made.folder, 'tmp')).filter((name) => name !== '.keep'),
  }
}

test('notarises and staples the image, and staples last', (t) => {
  const { run, calls, out, left, folder } = compiled(t)
  const { status, stdout, stderr } = run('macos-bundle.mjs', { env: secrets })
  assert.equal(stderr, '')
  assert.equal(status, 0)
  assert.deepEqual(out(), ['Sortwren_1.2.0_universal.dmg'])

  const image = 'target/universal-apple-darwin/release/bundle/dmg/Sortwren_1.2.0_universal.dmg'
  const [tauri, submit, staple, ...rest] = calls()
  assert.equal(tauri, 'tauri bundle --target universal-apple-darwin --bundles app,dmg')
  assert.match(
    submit,
    new RegExp(`^notarytool submit ${image} --key \\S+\\.p8 --key-id ABCDEFGHIJ `),
  )
  assert.ok(
    submit.endsWith(
      `--issuer ${secrets.APPLE_API_ISSUER} --wait --timeout 60m --output-format json`,
    ),
  )
  assert.equal(staple, `stapler staple ${image}`)
  assert.deepEqual(rest, [])

  assert.equal(readFileSync(join(folder, 'seen.p8'), 'utf8'), KEY)
  assert.equal(readFileSync(join(folder, 'seen.mode'), 'utf8'), '-rw-------\n')
  assert.deepEqual(left(), [])
  for (const name of ['APPLE_CERTIFICATE', 'APPLE_CERTIFICATE_PASSWORD', 'APPLE_API_KEY_BASE64']) {
    assert.ok(!(stdout + calls().join()).includes(secrets[name]), name)
  }
})

test('packs a rehearsal with its own configuration, under the version in it', (t) => {
  const { run, calls, out, write } = compiled(t, { tauri: TAURI.replaceAll('1.2.0', '99.0.1') })
  write('rehearsal.json', '{"version":"99.0.1"}')
  const args = ['--config', 'rehearsal.json']
  const { status, stderr } = run('macos-bundle.mjs', { args, env: secrets })
  assert.equal(stderr, '')
  assert.equal(status, 0)
  assert.equal(
    calls()[0],
    'tauri bundle --target universal-apple-darwin --bundles app,dmg --config rehearsal.json',
  )
  assert.match(calls()[1], /^notarytool submit \S+\/Sortwren_99\.0\.1_universal\.dmg /)
  assert.deepEqual(out(), ['Sortwren_99.0.1_universal.dmg'])
})

test('a configuration without a version changes no name', (t) => {
  const { run, out, write } = compiled(t)
  write('rehearsal.json', '{}')
  assert.equal(run('macos-bundle.mjs', { args: ['--config', 'rehearsal.json'] }).status, 0)
  assert.deepEqual(out(), ['Sortwren_1.2.0_universal-unsigned.dmg'])
})

test('stops before Tauri for any other argument, and for a file that it cannot read', (t) => {
  const { run, calls, write } = compiled(t)
  write('rehearsal.json', '{}')
  write('broken.json', '{')
  for (const args of [
    ['rehearsal.json'],
    ['--config'],
    ['--config', ''],
    ['--config', 'missing.json'],
    ['--config', 'broken.json'],
    ['--config', '{"version":"99.0.1"}'],
    ['--config', 'rehearsal.json', 'more'],
    ['--config', 'rehearsal.json', '--verbose'],
    ['-c', 'rehearsal.json'],
    ['--verbose'],
  ]) {
    const { status, stderr } = run('macos-bundle.mjs', { args })
    assert.equal(status, 1, args.join(' '))
    assert.notEqual(stderr, '', args.join(' '))
  }
  assert.deepEqual(calls(), [])
})

test('makes the program executable, as GitHub’s artifacts lose that', (t) => {
  const { run, folder } = compiled(t)
  run('macos-bundle.mjs')
  assert.equal(statSync(join(folder, PROGRAM)).mode & 0o777, 0o755)
})

test('makes the helper executable too, and Tauri gets both that way', (t) => {
  const { run, folder, out } = compiled(t)
  const { status, stderr } = run('macos-bundle.mjs')
  assert.equal(stderr, '')
  assert.equal(status, 0)
  assert.equal(statSync(join(folder, HELPER)).mode & 0o777, 0o755)
  assert.deepEqual(out(), ['Sortwren_1.2.0_universal-unsigned.dmg'])
})

test('without secrets, signs ad hoc and names the image unsigned', (t) => {
  const { run, calls, out, folder, write } = compiled(t)
  write('out/Sortwren_1.2.0_universal.dmg', 'from an earlier run')
  write('out/Sortwren_1.2.0_universal.app.tar.gz', 'from an earlier run')
  const empty = Object.fromEntries(Object.keys(secrets).map((name) => [name, '']))
  const { status, stderr } = run('macos-bundle.mjs', { env: empty })
  assert.equal(stderr, '')
  assert.equal(status, 0)
  assert.deepEqual(out(), ['Sortwren_1.2.0_universal-unsigned.dmg'])
  assert.equal(calls().length, 1)
  const seen = readFileSync(join(folder, 'tauri.env'), 'utf8')
  assert.deepEqual(seen.match(/^APPLE_.*$/gm), ['APPLE_SIGNING_IDENTITY=-'])
})

test('keeps from Tauri what is empty, and what makes it log the password', () => {
  const env = { ...secrets, APPLE_ID: '', TAURI_CLI_VERBOSITY: '2', RUST_LOG: 'debug', EMPTY: '' }
  assert.deepEqual(tauriEnvironment(env), { ...secrets, EMPTY: '' })
})

test('names the credentials that are missing', () => {
  assert.deepEqual(credentialProblems(secrets), [])
  const byHand = { ...secrets, APPLE_CERTIFICATE: '', APPLE_CERTIFICATE_PASSWORD: '' }
  assert.deepEqual(credentialProblems(byHand), [])
  const noKey = { ...byHand, APPLE_API_KEY_BASE64: '' }
  assert.deepEqual(credentialProblems({ ...noKey, APPLE_API_KEY_PATH: '/key.p8' }), [])
  assert.match(credentialProblems(noKey)[0], /: APPLE_API_KEY_BASE64 or APPLE_API_KEY_PATH\./)
  for (const name of Object.keys(secrets).slice(0, 5)) {
    assert.match(credentialProblems({ ...secrets, [name]: '' })[0], new RegExp(`: ${name}\\.`))
  }
})

test('stops before Tauri when credentials are missing or the key is none', (t) => {
  const { run, calls, left } = compiled(t)
  const some = run('macos-bundle.mjs', { env: { ...secrets, APPLE_API_KEY: '' } })
  assert.equal(some.status, 1)
  assert.match(some.stderr, /APPLE_API_KEY/)
  const noKey = run('macos-bundle.mjs', { env: { ...secrets, APPLE_API_KEY_BASE64: 'bm8ga2V5' } })
  assert.equal(noKey.status, 1)
  assert.match(noKey.stderr, /APPLE_API_KEY_BASE64 is not/)
  assert.doesNotMatch(noKey.stderr, /bm8ga2V5|no key/)
  assert.deepEqual(calls(), [])
  assert.deepEqual(left(), [])
})

test('never deletes a key file that was named by hand', (t) => {
  const { run, write, calls, left } = compiled(t)
  const mine = write('mine.p8', KEY)
  const env = { ...secrets, APPLE_API_KEY_PATH: mine }
  assert.equal(run('macos-bundle.mjs', { env }).status, 0)
  assert.ok(calls()[1].includes(`--key ${mine} `))
  assert.equal(readFileSync(mine, 'utf8'), KEY)
  assert.deepEqual(left(), [])
})

test('says what is missing without a compiled program', (t) => {
  const { run } = project(t)
  const { status, stderr } = run('macos-bundle.mjs')
  assert.equal(status, 1)
  assert.match(stderr, /There is no target\/universal-apple-darwin\/release\/sortwren\. Compile/)
  assert.match(stderr, new RegExp(`There is no ${HELPER}\\. Compile`))
})

test('stops before Tauri when only one of the two programs is there, and names the other', (t) => {
  for (const [missing, there] of [
    [HELPER, PROGRAM],
    [PROGRAM, HELPER],
  ]) {
    const { run, calls, out, folder } = compiled(t)
    rmSync(join(folder, missing))
    const { status, stderr } = run('macos-bundle.mjs', { env: secrets })
    assert.equal(status, 1)
    const advice = 'Compile it first, see "Build by hand" in docs/release.md.'
    assert.equal(stderr, `There is no ${missing}. ${advice}\n`)
    assert.deepEqual(calls(), [])
    assert.deepEqual(out(), [])
    // Nothing was changed for a run that packs nothing.
    assert.equal(statSync(join(folder, there)).mode & 0o777, 0o644)
  }
})

test('stops when Tauri fails, and deletes the key', (t) => {
  const { run, calls, out, left } = compiled(t, { tauri: 'exit 1' })
  const { status, stderr } = run('macos-bundle.mjs', { env: secrets })
  assert.equal(status, 1)
  assert.match(stderr, /Tauri failed/)
  assert.equal(calls().length, 1)
  assert.deepEqual(out(), [])
  assert.deepEqual(left(), [])
})

test('runs Tauri again when the image was busy, and shows what each run said', (t) => {
  const busy = 'echo "bundle_dmg.sh: hdiutil: create failed - Resource busy" >&2; exit 1'
  const once = `[ -e "$project/tried" ] || { touch "$project/tried"; ${busy}; }${TAURI}\necho packed`
  const made = compiled(t, { tauri: once })
  made.program('bin/sleep', '')
  const { status, stdout, stderr } = made.run('macos-bundle.mjs', { env: secrets })
  assert.equal(status, 0, stderr)
  assert.match(stderr, /bundle_dmg\.sh: hdiutil: create failed - Resource busy/)
  assert.match(stdout, /Trying again in 5 seconds\.\n(.*\n)*packed/)
  const names = made.calls().map((call) => call.split(' ', 2).join(' '))
  const run = 'tauri bundle'
  assert.deepEqual(names, [run, 'sleep 5', run, 'notarytool submit', 'stapler staple'])
  assert.deepEqual(made.out(), ['Sortwren_1.2.0_universal.dmg'])

  const always = compiled(t, { tauri: busy })
  always.program('bin/sleep', '')
  const failed = always.run('macos-bundle.mjs', { env: secrets })
  assert.equal(failed.status, 1)
  assert.match(failed.stderr, /Tauri failed with 1/)
  assert.equal(always.calls().filter((call) => call.startsWith('tauri')).length, 3)
  assert.deepEqual(always.out(), [])
  assert.deepEqual(always.left(), [])
})

test('stops when Tauri made an image for another version', (t) => {
  const { run, out } = compiled(t)
  const env = { GITHUB_REF_TYPE: 'tag', GITHUB_REF_NAME: 'v1.3.0' }
  const { status, stderr } = run('macos-bundle.mjs', { env })
  assert.equal(status, 1)
  assert.match(stderr, /Tauri made no Sortwren_1\.3\.0_universal\.dmg/)
  assert.deepEqual(out(), [])
})

test('reads the status and the ID from Apple’s answer', () => {
  assert.deepEqual(submission(answer('Accepted')), { id: ID, status: 'Accepted' })
  for (const text of ['', 'null', 'Error: HTTP status code: 500', '[]']) {
    assert.deepEqual(submission(text), { id: undefined, status: undefined }, text)
  }
})

test('takes only Accepted, whatever the exit code', (t) => {
  const accepted = compiled(t, { submit: `echo '${answer('Accepted')}'; exit 1` })
  assert.equal(accepted.run('macos-bundle.mjs', { env: secrets }).status, 0)

  for (const [status, advice] of [
    ['Invalid', /Fix what Apple’s log names/],
    ['In Progress', /Run the failed job again later/],
    ['accepted', /Run the failed job again later/],
  ]) {
    const { run, calls, out, left } = compiled(t, {
      submit: `echo '${answer(status)}'`,
      log: 'echo "issue: no secure timestamp"',
    })
    const result = run('macos-bundle.mjs', { env: secrets })
    assert.equal(result.status, 1, status)
    assert.match(result.stderr, new RegExp(`status ${status}, submission ${ID}`))
    assert.match(result.stderr, advice)
    assert.match(result.stdout, /issue: no secure timestamp/)
    assert.match(calls().at(-1), new RegExp(`^notarytool log ${ID} --key `))
    assert.deepEqual(out(), [])
    assert.deepEqual(left(), [])
  }
})

test('says why there is no log', (t) => {
  const failed = compiled(t, {
    submit: `echo '${answer('Invalid')}'`,
    log: 'echo "Submission log is not yet available" >&2; exit 69',
  }).run('macos-bundle.mjs', { env: secrets })
  assert.equal(failed.status, 1)
  assert.match(failed.stderr, new RegExp(`status Invalid, submission ${ID}`))
  assert.match(failed.stdout, /log could not be fetched: Submission log is not yet available/)

  const { run, calls } = compiled(t, { submit: 'echo "Error: HTTP status code: 500" >&2; exit 1' })
  const noJson = run('macos-bundle.mjs', { env: secrets })
  assert.equal(noJson.status, 1)
  assert.match(noJson.stderr, /status unknown, submission unknown/)
  assert.match(noJson.stdout, /no submission ID.*HTTP status code: 500/)
  assert.doesNotMatch(calls().join('\n'), /notarytool log|stapler/)
})

test('stops when the ticket cannot be stapled', (t) => {
  const { run, out } = compiled(t, { stapler: 'echo "Could not find base64 ticket"; exit 65' })
  const { status, stderr } = run('macos-bundle.mjs', { env: secrets })
  assert.equal(status, 1)
  assert.match(stderr, /could not be stapled: Could not find base64 ticket/)
  assert.deepEqual(out(), [])
})

test('stops Tauri and what it started after 120 minutes, and deletes the key', async (t) => {
  const { folder, env, calls, out } = compiled(t, {
    tauri:
      'echo "$APPLE_API_KEY_PATH" >> "$project/calls.log"\nsleep 600 & echo $! >> "$project/calls.log"\nwait',
  })
  const before = process.cwd()
  t.after(() => process.chdir(before))
  process.chdir(folder)

  t.mock.timers.enable({ apis: ['setTimeout'] })
  let ended = false
  const result = bundle({ ...env, ...secrets }).finally(() => (ended = true))
  result.catch(() => {})
  await until(() => calls().length === 3)
  const [, key, sleep] = calls()
  // Without this, a failure here would leave the test waiting for it.
  t.after(() => running(sleep) && process.kill(Number(sleep)))
  assert.ok(existsSync(key))

  t.mock.timers.tick(120 * 60_000 - 1)
  assert.ok(running(sleep))
  t.mock.timers.tick(1)
  await until(() => ended && !running(sleep))
  await assert.rejects(
    result,
    /tauri did not finish within 120 minutes.*Run the failed job again later.*not the build/,
  )
  assert.deepEqual(out(), [])
  assert.ok(!existsSync(key))
})
