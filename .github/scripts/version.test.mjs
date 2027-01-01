// Run with: node --test .github/scripts/version.test.mjs
import assert from 'node:assert/strict'
import { test } from 'node:test'
import { clean, compare, isStable, nextVersion, parse, readCommit, withoutReverted } from './version.mjs'

const commits = (...messages) => messages.map((message) => readCommit(`abc1234\n${message}`))
const next = (overrides) => nextVersion({ tags: ['v0.4.2'], commits: [], ...overrides })

test('the highest level among the commits decides', () => {
  const rows = [
    [['fix: a', 'feat: b', 'fix!: c'], '0.5.0', '2.0.0'],
    [['chore(deps)!: a'], '0.5.0', '2.0.0'],
    [['docs: a\nBREAKING CHANGE: b'], '0.5.0', '2.0.0'],
    [['docs: a\nWhy.\n\nBREAKING-CHANGE: b'], '0.5.0', '2.0.0'],
    [['An old habit\nBREAKING CHANGE: b'], '0.5.0', '2.0.0'],
    [['fix: a', 'feat(mail): b', 'docs: c'], '0.5.0', '1.5.0'],
    [['fix: a', 'docs: b'], '0.4.3', '1.4.3'],
    [['perf: a'], '0.4.3', '1.4.3'],
  ]
  for (const [messages, below, above] of rows) {
    const from = (tag) => nextVersion({ tags: [tag], commits: commits(...messages) })
    assert.deepEqual(from('v0.4.2'), { version: below, problems: [] }, messages[0])
    assert.deepEqual(from('v1.4.2'), { version: above, problems: [] }, messages[0])
  }
})

test('asks for a version when no commit calls for a release', () => {
  for (const tags of [['v0.4.2'], ['v1.4.2']]) {
    for (const messages of [[], ['docs: a', 'feature: b', 'BREAKING CHANGE in the middle']]) {
      const { version, problems } = nextVersion({ tags, commits: commits(...messages) })
      assert.equal(version, undefined)
      assert.match(problems[0], /Name the version/)
    }
  }
})

test('counts from the highest stable tag, and does not count pre-releases as stable', () => {
  const tags = ['v0.9.0', 'v0.10.0', 'v0.11.0-rc.1', 'nightly', 'v1', 'v2.0.0+build']
  assert.equal(next({ tags, commits: commits('feat: a') }).version, '0.11.0')
})

test('--rc takes the number after the highest one for that version', () => {
  const feat = commits('feat: a')
  assert.equal(next({ rc: true, commits: feat }).version, '0.5.0-rc.1')
  const tags = ['v0.4.2', 'v0.5.0-rc.9', 'v0.5.0-rc.10', 'v0.5.0-rc.2', 'v0.4.2-rc.30']
  assert.equal(next({ rc: true, tags, commits: feat }).version, '0.5.0-rc.11')
  assert.equal(next({ rc: true, tags: [], named: '0.1.0' }).version, '0.1.0-rc.1')
  assert.match(next({ rc: true, named: '0.5.0-rc.1' }).problems[0], /without a suffix/)
})

test('orders versions as Semantic Versioning does', () => {
  const ordered = [
    '0.9.9',
    '1.0.0-1',
    '1.0.0-alpha',
    '1.0.0-alpha.1',
    '1.0.0-rc.9',
    '1.0.0-rc.10',
    '1.0.0',
    '1.0.1-rc.1',
    '1.0.10',
    '1.2.0',
    '10.0.0',
  ]
  const shuffled = ordered.toReversed()
  assert.deepEqual(shuffled.sort((a, b) => compare(parse(a), parse(b))), ordered)
  assert.equal(compare(parse('1.0.0-rc.1'), parse('1.0.0-rc.1')), 0)
})

test('a version you name wins, and it says when the commits suggest a higher one', () => {
  const breaking = commits('feat!: a')
  const lower = next({ tags: ['v1.4.2'], named: '1.4.3', commits: breaking })
  assert.equal(lower.version, '1.4.3')
  assert.match(lower.hint, /since v1\.4\.2 suggest 2\.0\.0/)
  for (const named of ['2.0.0', '2.0.0-rc.1', '3.0.0']) {
    const found = next({ tags: ['v1.4.2'], named, commits: breaking })
    assert.deepEqual(found, { version: named, problems: [] })
  }
})

test('without a stable tag or with --since, you have to name the version', () => {
  const feat = commits('feat: a')
  assert.match(next({ tags: [], commits: feat }).problems[0], /no stable release.*Name the version/)
  const since = { tags: ['v1.1.0', 'v1.2.0'], since: 'v1.1.0', commits: feat }
  assert.match(next(since).problems[0], /--since.*Name the version/)
  assert.deepEqual(next({ ...since, named: '1.2.1' }), { version: '1.2.1', problems: [] })
  const breaking = { ...since, named: '1.2.1', commits: commits('feat!: a') }
  assert.match(next(breaking).hint, /since v1\.1\.0 suggest 2\.0\.0/)
})

test('refuses what is not a version, or not higher than every version tag', () => {
  const wrong = ['', 'v1.0.0', '1.0', '01.0.0', '1.0.0-', '1.0.0-rc.01', '1.0.0+a', '1.0.0\n']
  for (const named of wrong) {
    assert.match(next({ named }).problems[0], /not a version/, named)
  }
  const tags = ['v0.4.2', 'v0.5.0-rc.2']
  for (const named of ['0.4.1', '0.4.2', '0.5.0-rc.1', '0.5.0-rc.2']) {
    assert.match(next({ tags, named }).problems[0], /not higher than the tag v0\.5\.0-rc\.2/, named)
  }
  assert.deepEqual(next({ tags, named: '0.5.0' }).problems, [])
})

test('tells a stable version from a pre-release', () => {
  assert.equal(isStable('1.2.0'), true)
  assert.equal(isStable('1.2.0-rc.1'), false)
  assert.equal(isStable('latest'), false)
})

test('reads the parts of a commit', () => {
  const read = (message) => readCommit(`abc1234\n${message}`)
  assert.deepEqual(read('feat(mail): show pictures\nWhy.'), {
    hash: 'abc1234',
    type: 'feat',
    breaking: false,
    subject: 'feat(mail): show pictures',
    text: 'show pictures',
  })
  assert.equal(read('Fix: a').type, 'fix')
  assert.equal(read('feature: a').type, undefined)
  assert.equal(read('Tidy up').text, 'Tidy up')
  assert.equal(read('feat!: a').text, 'a')
})

test('a breaking change takes the text of its footer, over several lines', () => {
  const footer = 'BREAKING CHANGE: sign in\nagain once.\nCo-Authored-By: A <a@example.com>'
  assert.equal(readCommit(`abc1234\nfeat!: a\nWhy.\n\n${footer}`).text, 'sign in again once.')
  assert.equal(readCommit('abc1234\nfeat!: a\n\nBREAKING CHANGE:\n').text, 'a')
  const two = 'BREAKING CHANGE: one.\nBREAKING CHANGE: two.\n\nMore.'
  assert.equal(readCommit(`abc1234\nfeat: a\n\n${two}`).text, 'one. two.')
})

test('removes control characters', () => {
  const hostile = 'a\u001b[31m\u0007b\u009b\u202ec\u2028::error::\td\r\n'
  assert.equal(clean(hostile), 'a[31mbc ::error:: d')
  assert.equal(readCommit('abc1234\nfix: a\u001b]0;x\u0007\r\n').text, 'a]0;x')
})

test('a commit and the one that took it back cancel each other, newest first', () => {
  const left = (...subjects) =>
    withoutReverted(subjects.map((subject) => ({ subject }))).map(({ subject }) => subject)
  assert.deepEqual(left('revert: feat: a (#5)', 'fix: b', 'feat: a (#4)'), ['fix: b'])
  assert.deepEqual(left('Revert "feat: a (#4)" (#5)', 'feat: a (#4)'), [])
  // Taken back, and then put in again.
  const again = 'Revert "Revert "feat: a (#4)" (#5)" (#6)'
  assert.deepEqual(left(again, 'Revert "feat: a (#4)" (#5)', 'feat: a (#4)'), ['feat: a (#4)'])
  // What was released already stays in the list, and so does a later commit of the same name.
  assert.deepEqual(left('revert: feat: old'), ['revert: feat: old'])
  assert.deepEqual(left('feat: a', 'revert: feat: a', 'feat: a'), ['feat: a'])
})
