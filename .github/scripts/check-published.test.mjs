// Asks a server on this computer, never GitHub.
// Run with: node --test .github/scripts/check-published.test.mjs
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { createServer } from 'node:http'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { checkPublished } from './check-published.mjs'

const FEED = '/releases/latest/download/latest.json'
const FILES = ['/releases/download/v1.2.0/a.app.tar.gz', '/releases/download/v1.2.0/a.deb']

/** Answers as GitHub does after publishing v1.2.0, except for what a test changes. */
async function server(t, changes = {}) {
  const asked = []
  const http = createServer((request, response) => {
    asked.push(request)
    const base = `http://${request.headers.host}`
    const platforms = {
      'darwin-aarch64': { url: base + FILES[0], signature: 'x' },
      'linux-x86_64-deb': { url: base + FILES[1], signature: '' },
    }
    const answers = {
      '/releases/latest': { to: '/releases/tag/v1.2.0' },
      '/releases/tag/v1.2.0': { body: 'page' },
      '/releases/tag/v1.1.0': { body: 'page' },
      '/releases/tag/v1.2.0-rc.1': { body: 'page' },
      '/releases': { body: 'page' },
      [FEED]: { body: JSON.stringify({ version: '1.2.0', platforms }) },
      [FILES[0]]: { to: '/storage' },
      [FILES[1]]: { body: 'package' },
      '/storage': { body: 'archive' },
      ...changes,
    }
    const found = answers[request.url.split('?')[0]] ?? { status: 404 }
    const { status = 200, to, body } = typeof found === 'function' ? found() : found
    if (to) response.writeHead(302, { location: to })
    else response.writeHead(status)
    response.end(body)
  })
  await new Promise((resolve) => http.listen(0, '127.0.0.1', resolve))
  t.after(() => {
    http.closeAllConnections()
    http.close()
  })
  return { address: `http://127.0.0.1:${http.address().port}`, asked, http }
}

/** Once, unless a test gives it time for a second try. */
const check = (address, tag = 'v1.2.0', times = {}) =>
  checkPublished(tag, { address, time: 0, pause: 1, ...times })

test('accepts a release whose addresses all answer, without signing in', async (t) => {
  const { address, asked } = await server(t)
  assert.deepEqual(await check(address), [])
  const paths = asked.map(({ url }) => url)
  for (const path of ['/releases/latest', FEED, ...FILES]) assert.ok(paths.includes(path), path)
  for (const { headers } of asked) {
    assert.equal(headers.authorization, undefined)
    assert.equal(headers.cookie, undefined)
  }
})

test('names another release that is still the latest', async (t) => {
  const { address } = await server(t, { '/releases/latest': { to: '/releases/tag/v1.1.0' } })
  const found = await check(address)
  assert.equal(found.length, 1)
  assert.match(found[0], /\/releases\/latest leads to \S+\/tag\/v1\.1\.0, not to v1\.2\.0/)
})

test('names a wrong or unreadable latest.json', async (t) => {
  const rows = [
    [{ body: '{"version":"1.1.0","platforms":{}}' }, /version "1\.1\.0", not 1\.2\.0/],
    [{ body: '{"platforms":{}}' }, /version undefined, not 1\.2\.0/],
    [{ body: '{"version":"1.2.0","platforms":{}}' }, /no address/],
    [{ body: '{"version":"1.2.0","platforms":{"a":null}}' }, /undefined does not answer/],
    [{ body: 'null' }, /version undefined/],
    [{ body: '<html>' }, /latest\.json is not JSON/],
    [{ status: 404 }, /latest\.json answers 404/],
  ]
  for (const [answer, message] of rows) {
    const { address } = await server(t, { [FEED]: answer })
    assert.match((await check(address)).join('\n'), message)
  }
})

test('names each address in latest.json that does not answer', async (t) => {
  const { address } = await server(t, { '/storage': { status: 403 }, [FILES[1]]: { status: 404 } })
  const found = await check(address)
  assert.equal(found.length, 2)
  assert.match(found[0], /a\.app\.tar\.gz answers 403/)
  assert.match(found[1], /a\.deb answers 404/)

  const dead = await server(t)
  dead.http.closeAllConnections()
  await new Promise((resolve) => dead.http.close(resolve))
  const body = JSON.stringify({ version: '1.2.0', platforms: { a: { url: `${dead.address}/a` } } })
  const other = await server(t, { [FEED]: { body } })
  const [problem] = await check(other.address)
  assert.ok(problem.includes(`${dead.address}/a does not answer`), problem)
})

test('a pre-release must not be the latest, and needs no feed', async (t) => {
  const tag = 'v1.2.0-rc.1'
  for (const answer of [
    { to: '/releases/tag/v1.1.0' },
    // Without a stable release GitHub leads to the list.
    { to: '/releases' },
    { status: 404 },
  ]) {
    const { address, asked } = await server(t, { '/releases/latest': answer })
    assert.deepEqual(await check(address, tag), [])
    assert.ok(!asked.some(({ url }) => url === FEED))
  }
  const wrong = await server(t, { '/releases/latest': { to: `/releases/tag/${tag}` } })
  assert.match((await check(wrong.address, tag))[0], /leads to the pre-release v1\.2\.0-rc\.1/)
  const broken = await server(t, { '/releases/latest': { status: 500 } })
  assert.match((await check(broken.address, tag))[0], /answers 500/)
})

test('asks again until the answer is right', async (t) => {
  let times = 0
  const latest = () => ({ to: `/releases/tag/${times++ === 0 ? 'v1.1.0' : 'v1.2.0'}` })
  const { address } = await server(t, { '/releases/latest': latest })
  assert.deepEqual(await check(address, 'v1.2.0', { time: 5000 }), [])
  assert.equal(times, 2)
})

test('gives up when the time is over, and says what it got last', async (t) => {
  // Each round takes 40 ms on this clock, however busy the computer is.
  t.mock.timers.enable({ apis: ['Date'] })
  let times = 0
  const latest = () => {
    t.mock.timers.tick(40)
    return { to: `/releases/tag/v1.1.0?${++times}` }
  }
  const { address } = await server(t, { '/releases/latest': latest })
  const [problem] = await check(address, 'v1.2.0', { time: 100, pause: 10 })
  assert.equal(times, 3)
  assert.ok(problem.includes(`v1.1.0?${times},`), problem)
})

test('refuses what is not a version before it asks anybody', () => {
  const script = fileURLToPath(new URL('check-published.mjs', import.meta.url))
  for (const tag of [[], ['1.2.0'], ['latest']]) {
    const { status, stderr } = spawnSync(process.execPath, [script, ...tag], { encoding: 'utf8' })
    assert.equal(status, 1)
    assert.match(stderr, /is not a version tag\. Use one such as v1\.2\.0/)
  }
})

test('pnpm knows the command', () => {
  const { scripts } = JSON.parse(readFileSync(new URL('../../package.json', import.meta.url)))
  assert.equal(scripts['release:published'], 'node .github/scripts/check-published.mjs')
})
