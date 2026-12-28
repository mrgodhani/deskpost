import assert from 'node:assert/strict'
import { once } from 'node:events'
import { spawn } from 'node:child_process'
import { test } from 'node:test'
import { fileNames, main, releaseVersion, run, said, unlessBusy } from './macos-shared.mjs'
import { project, running, until } from './testing/stand-ins.mjs'

test('takes the version from the tag, and outside a tag from package.json', () => {
  const packageJson = '{"version":"1.2.0"}'
  const tag = { GITHUB_REF_TYPE: 'tag', GITHUB_REF_NAME: 'v1.3.0-rc.1' }
  assert.equal(releaseVersion(tag, packageJson), '1.3.0-rc.1')
  assert.equal(releaseVersion({}, packageJson), '1.2.0')
  const branch = { GITHUB_REF_TYPE: 'branch', GITHUB_REF_NAME: 'v2' }
  assert.equal(releaseVersion(branch, packageJson), '1.2.0')
})

test('names the files as the release expects them', () => {
  assert.deepEqual(fileNames('1.2.0'), {
    image: 'Sortwren_1.2.0_universal.dmg',
    unsigned: 'Sortwren_1.2.0_universal-unsigned.dmg',
    archive: 'Sortwren_1.2.0_universal.app.tar.gz',
  })
})

test('gives back what a program printed and how it ended', async () => {
  const result = await run('sh', ['-c', 'echo out; echo err >&2; exit 3'])
  assert.deepEqual(result, { status: 3, stdout: 'out\n', stderr: 'err\n' })
  assert.equal(said(result), 'err; out')
})

test('tries again only when a disk image was busy, and three times at most', async (t) => {
  const { env } = project(t, { programs: { sleep: '' } })
  const before = process.env.PATH
  t.after(() => (process.env.PATH = before))
  process.env.PATH = env.PATH
  t.mock.method(console, 'log', () => {})
  const busy = { status: 1, stdout: '', stderr: 'hdiutil: create failed - Resource busy\n' }
  const attach = 'hdiutil: attach failed - Resource temporarily unavailable'
  const done = { status: 0, stdout: attach, stderr: '' }
  const other = { ...busy, stderr: 'hdiutil: create failed - No space left on device\n' }
  for (const [results, tries] of [
    [[done], 1],
    [[other, done], 1],
    [[busy, done], 2],
    [[{ ...busy, stdout: attach, stderr: '' }, other, done], 2],
    [[busy, busy, done], 3],
    [[busy, busy, busy, done], 3],
  ]) {
    let count = 0
    assert.equal(await unlessBusy(async () => results[count++]), results[tries - 1])
    assert.equal(count, tries)
  }
})

test('says which program cannot be started', async () => {
  await assert.rejects(run('sortwren-no-such-program', []), /Cannot start sortwren-no-such-program/)
  // Node refuses this one at once, instead of reporting it later.
  const listeners = process.listenerCount('SIGTERM')
  await assert.rejects(run('sh', ['\0'], { minutes: 1 }), /Cannot start sh/)
  assert.equal(process.listenerCount('SIGTERM'), listeners)
})

test('prints each problem in one line, and marks it as an error in CI', async (t) => {
  const { CI } = process.env
  t.after(() => {
    process.exitCode = 0
    if (CI === undefined) delete process.env.CI
    else process.env.CI = CI
  })
  const printed = t.mock.method(console, 'error', () => {}).mock
  process.env.CI = 'true'
  await main(async () => ['100% wrong\nin two lines', 'Second.'])
  assert.equal(process.exitCode, 1)
  process.env.CI = ''
  await main(async () => {
    throw new Error('Broken.')
  })
  assert.deepEqual(
    printed.calls.map((call) => call.arguments[0]),
    ['::error::100%25 wrong%0Ain two lines', '::error::Second.', 'Broken.'],
  )
})

test('stops what it started when it is stopped itself, and still cleans up', async (t) => {
  const { folder, write, program, calls } = project(t)
  program('bin/slow', 'sleep 20 & echo $! >> "$project/calls.log"\nwait')
  const script = write(
    'script.mjs',
    `import childProcess from 'node:child_process'
     import { syncBuiltinESMExports } from 'node:module'
     // Holds the script right after each start, so that the signal comes at the worst moment.
     const { spawn } = childProcess
     childProcess.spawn = (...args) => {
       const child = spawn(...args)
       Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, 1000)
       return child
     }
     syncBuiltinESMExports()
     const { main, run } = await import(${JSON.stringify(new URL('macos-shared.mjs', import.meta.url).href)})
     await main(async () => {
       try { await run('${folder}/bin/slow', []) } finally { console.log('cleaned up') }
     })`,
  )
  const child = spawn(process.execPath, [script], { stdio: ['ignore', 'pipe', 'pipe'] })
  let output = ''
  for (const stream of [child.stdout, child.stderr]) stream.on('data', (text) => (output += text))
  await until(() => calls().length === 2)
  child.kill('SIGTERM')
  const [status] = await once(child, 'close')
  assert.equal(status, 1)
  assert.match(output, /cleaned up/)
  assert.match(output, /slow was stopped by SIGTERM/)
  await until(() => !running(calls()[1]))
})
