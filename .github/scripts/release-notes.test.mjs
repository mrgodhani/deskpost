// Run with: node --test .github/scripts/release-notes.test.mjs
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { copyFileSync, mkdirSync, mkdtempSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { notesFor, sectionsOf } from './release-notes.mjs'

const script = fileURLToPath(new URL('release-notes.mjs', import.meta.url))

const changelog = (notes) => `# Changelog

## 1.2.0

${notes}

## 1.2.0-rc.1

- The trial
`

test('gives the section of a tag without its heading', () => {
  const text = changelog('### New\n\n- Search is faster\n- Write to help@example.com')
  assert.deepEqual(notesFor(text, 'v1.2.0'), {
    notes: '### New\n\n- Search is faster\n- Write to help@example.com',
    problems: [],
  })
  assert.equal(notesFor(text, 'v1.2.0-rc.1').notes, '- The trial')
  assert.equal(notesFor(text.replaceAll('\n', '\r\n'), 'v1.2.0-rc.1').notes, '- The trial')
})

test('finds every section of a version, up to the next heading of its level', () => {
  const text = '# Changelog\r\n\r\n##  1.2.0 \r\n### New\r\n- A\r\n## 1.2.0-rc.1\r\n## 1.2.0\r\n- B'
  assert.deepEqual(sectionsOf(text, '1.2.0'), [
    { line: 3, below: ['### New', '- A'], next: { title: '1.2.0-rc.1', line: 6 } },
    { line: 7, below: ['- B'], next: undefined },
  ])
  assert.deepEqual(sectionsOf(text, '1.2.0-rc.1')[0].below, [])
  assert.deepEqual(sectionsOf(text, '1.2'), [])
})

test('rejects a tag that is not a version', () => {
  for (const tag of [undefined, 'latest', '1.2.0', 'v1.2']) {
    assert.match(notesFor(changelog('- Text'), tag).problems[0], /not a version/)
  }
})

test('rejects a missing, empty or repeated section', () => {
  assert.match(notesFor(changelog('- Text'), 'v1.3.0').problems[0], /no section "## 1\.3\.0"/)
  assert.match(notesFor(changelog(''), 'v1.2.0').problems[0], /line 3 .*no notes/)
  assert.match(notesFor(changelog('### New\n\n### Fixed'), 'v1.2.0').problems[0], /no notes/)
  assert.match(notesFor(changelog('- Text\n\n## 1.2.0'), 'v1.2.0').problems[0], /lines 3 and 7/)
})

test('stops at a second-level heading inside the notes, which would cut them short', () => {
  const { problems } = notesFor(changelog('- One\n\n## Fixed\n\n- Two'), 'v1.2.0')
  assert.equal(problems.length, 1)
  assert.match(problems[0], /line 7 .*third level/)
})

test('names the line of anything that must not be published, but never its text', () => {
  const rejected = {
    '- [draft] zebra': /draft/,
    '- \\[draft\\] zebra': /draft/,
    '- zebra <b>': /HTML/,
    '- zebra </details>': /HTML/,
    '<!-- zebra -->': /HTML/,
    '- ![zebra](https://example.com/a.png)': /image/,
    '- Thanks to @zebra': /@name/,
    '@zebra': /@name/,
    '- _@zebra_ and (@zebra)': /@name/,
    '- &#64;zebra': /@name/,
  }
  for (const [line, reason] of Object.entries(rejected)) {
    const { notes, problems } = notesFor(changelog(`- Fine\n${line}`), 'v1.2.0')
    assert.equal(notes, '', line)
    assert.equal(problems.length, 1, line)
    assert.match(problems[0], /line 6 /, line)
    assert.match(problems[0], reason, line)
    assert.doesNotMatch(problems[0], /zebra/, line)
  }
})

test('looks only at the section of the tag', () => {
  const text = `${changelog('- Fine')}\n## 1.1.0\n\n- [draft] <b> @zebra\n`
  assert.deepEqual(notesFor(text, 'v1.2.0').problems, [])
})

test('as a program, prints the notes alone or fails without printing them', (t) => {
  const root = realpathSync(mkdtempSync(join(tmpdir(), 'release-notes-')))
  t.after(() => rmSync(root, { recursive: true }))
  mkdirSync(join(root, '.github/scripts'), { recursive: true })
  const copy = join(root, '.github/scripts/release-notes.mjs')
  copyFileSync(script, copy)
  const run = (notes, CI = '') => {
    writeFileSync(join(root, 'CHANGELOG.md'), changelog(notes))
    const env = { ...process.env, CI }
    return spawnSync(process.execPath, [copy, 'v1.2.0'], { encoding: 'utf8', env })
  }

  const good = run('- Search is faster')
  assert.deepEqual([good.status, good.stdout, good.stderr], [0, '- Search is faster\n', ''])
  const bad = run('- [draft] zebra', 'true')
  assert.deepEqual([bad.status, bad.stdout], [1, ''])
  assert.match(bad.stderr, /^::error::CHANGELOG\.md line 5 /)
  assert.doesNotMatch(bad.stderr, /zebra/)
})

test('as a program, says which version this repository has no notes for', () => {
  const { status, stderr } = spawnSync(process.execPath, [script, 'v999.0.0'], { encoding: 'utf8' })
  assert.equal(status, 1)
  assert.match(stderr, /no section "## 999\.0\.0"/)
})
