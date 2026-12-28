import assert from 'node:assert/strict'
import { readFileSync } from 'node:fs'
import { describe, it } from 'node:test'
import { asText, entry, missingParts, NO_LINE, pack, reviewProblems } from './list.mjs'

const own = (file) => readFileSync(new URL(`texts/${file}`, import.meta.url), 'utf8')
const MIT = own('MIT.txt')
const APACHE = own('Apache-2.0.txt')
const mit = (line) => ({ path: 'LICENSE-MIT', text: `${line}\n\n${MIT}` })
const apache = { path: 'LICENSE-APACHE', text: APACHE }
const item = (more = {}) => ({
  name: 'example',
  version: '1.2.0',
  licence: 'MIT',
  authors: [],
  systems: ['Linux'],
  source: 'https://example.org',
  texts: [mit('Copyright (c) 2020 Ann')],
  lines: [],
  ...more,
})

describe('making an entry', () => {
  it('takes only the texts of the licence it chose, and says what was offered', () => {
    const made = entry(
      item({ licence: 'Apache-2.0 OR MIT', texts: [apache, mit('Copyright (c) 2020 Ann')] }),
    )
    assert.deepEqual(made.problems, [])
    assert.equal(made.entry.licence, 'MIT')
    assert.equal(made.entry.offered, 'Apache-2.0 OR MIT')
    assert.equal(made.entry.texts.length, 1)
  })
  it('takes the other licence when the first has no usable text', () => {
    for (const texts of [[apache], [apache, mit('Copyright (c) <year> <owner>')]]) {
      const made = entry(item({ licence: 'MIT OR Apache-2.0', texts }))
      assert.deepEqual(made.problems, [])
      assert.equal(made.entry.licence, 'Apache-2.0')
    }
  })
  it('keeps notices and the texts of single parts', () => {
    const notice = { path: 'NOTICE', text: 'Copyright 2019 Bob' }
    const part = { path: 'src/part/LICENSE', text: APACHE }
    const made = entry(item({ licence: 'MIT OR Apache-2.0', texts: [notice, part, mit('')] }))
    assert.equal(made.entry.licence, 'MIT')
    assert.equal(made.entry.texts.length, 3)
  })
  it('keeps the holder that only the other licence names', () => {
    const other = { path: 'LICENSE-0BSD', text: `Copyright (C) Bob\n${own('dlopen2.txt')}` }
    other.text = other.text.replace(/Permission is hereby granted[\s\S]*/, '')
    other.text += 'Permission to use, copy, modify, and/or distribute this software for any purpose'
    const made = entry(
      item({ licence: '0BSD OR MIT', texts: [{ path: 'LICENSE-MIT', text: MIT }, other] }),
    )
    assert.equal(made.entry.licence, 'MIT')
    assert.ok(made.entry.statements.includes('Copyright (C) Bob'))
    assert.ok(!made.entry.notes.includes(NO_LINE))
  })
  it('says so when there is no copyright line, and names the authors', () => {
    const bare = { texts: [{ path: 'LICENSE', text: MIT }], authors: ['Ann <ann@example.org>'] }
    assert.deepEqual(entry(item(bare)).entry.notes, ['Authors: Ann', NO_LINE])
    assert.deepEqual(entry(item({ ...bare, lines: ['Copyright 2011 Bob'] })).entry.notes, [])
  })
  it('says where the source of a package under the Mozilla licence is', () => {
    const text = 'Mozilla Public License Version 2.0\n1. Definitions\nCopyright (c) 2020 Ann'
    const made = entry(
      item({
        licence: 'MPL-2.0',
        choice: { also: ['MPL-2.0'] },
        texts: [{ path: 'LICENSE', text }],
        download: 'https://x.test/1',
      }),
    )
    assert.deepEqual(made.entry.notes, [
      'The exact source code of this version is at https://x.test/1.',
    ])
  })
  it('stops when a text is missing', () =>
    assert.match(
      entry(item({ texts: [] })).problems[0],
      /^example 1\.2\.0 has no licence text for MIT/,
    ))
  it('stops at copyleft for a part, although the package says MIT', () => {
    const gpl = {
      path: 'src/part/COPYING',
      text: 'GNU GENERAL PUBLIC LICENSE\n Version 2, June 1991\n\n Copyright (C) 1989, 1991 Free Software Foundation',
    }
    const made = entry(item({ texts: [mit('Copyright (c) 2020 Ann'), gpl] }))
    assert.match(made.problems[0], /^example 1\.2\.0 has a text of the licence GPL \(src\/part/)
  })
  it('stops when a text still has a blank', () =>
    assert.match(
      entry(item({ texts: [mit('Copyright (c) <year> <name>')] })).problems[0],
      /^example 1\.2\.0 has a text with the blank <year>/,
    ))
  it('stops at a licence that is not accepted or cannot be read', () => {
    assert.match(entry(item({ licence: 'GPL-3.0-only' })).problems[0], /example 1\.2\.0 .*GPL-3\.0/)
    assert.match(entry(item({ licence: null })).problems[0], /example 1\.2\.0 .*cannot be read/)
  })
})

describe('checking the reviewed choices', () => {
  const pkg = (name, version = '1.0.0') => ({ name, version })
  const state = (more = {}) => ({
    choices: {
      rust: '1.0.0',
      packages: { reviewed: { version: '1.0.0', add: ['a.txt'], why: 'because' } },
      buildOnly: [{ why: 'because', names: ['macros'] }],
      parts: [{ name: 'Loader', with: ['reviewed', '1.0.0'] }],
      texts: { 'a.txt': { from: 'https://example.org' } },
    },
    shipped: [pkg('reviewed'), pkg('plain')],
    building: [pkg('macros')],
    files: ['a.txt'],
    rust: '1.0.0',
    workflows: { 'ci.yml': '1.0.0' },
    ...more,
  })
  const only = (more, expected) => {
    const problems = reviewProblems(state(more))
    assert.ok(problems.length > 0)
    assert.match(problems[0], expected)
  }
  it('has nothing to say when all is reviewed', () => assert.deepEqual(reviewProblems(state()), []))
  it('lets a new version pass that needs no choice', () =>
    assert.deepEqual(
      reviewProblems(
        state({
          shipped: [pkg('reviewed'), pkg('plain', '9.0.0')],
          building: [pkg('macros', '9.0.0')],
        }),
      ),
      [],
    ))
  it('stops for a new version of a reviewed package', () => {
    const problems = reviewProblems(state({ shipped: [pkg('reviewed', '1.0.1')] }))
    assert.match(problems[0], /^reviewed 1\.0\.1 is in use, but version 1\.0\.0 was reviewed/)
    assert.match(problems[1], /^Loader was reviewed for reviewed 1\.0\.0/)
  })
  it('stops for a choice that nothing uses', () =>
    only({ shipped: [pkg('plain')] }, /^reviewed has a reviewed choice, but is not used/))
  it('stops for a new package that only builds', () =>
    only(
      { building: [pkg('macros'), pkg('new', '2.0.0')] },
      /^new 2\.0\.0 is only used for building/,
    ))
  it('stops for another Rust, here or in a workflow', () => {
    only({ rust: '1.1.0' }, /^Rust 1\.1\.0 is in use, but the notices of 1\.0\.0/)
    only({ workflows: { 'ci.yml': '1.1.0' } }, /^ci\.yml builds with Rust 1\.1\.0/)
  })
  it('stops for a copied text that is missing, unused or of unknown origin', () => {
    only({ files: [] }, /a\.txt is missing/)
    only({ files: ['a.txt', 'b.txt'] }, /b\.txt is not used/)
    const { choices } = state()
    only({ choices: { ...choices, texts: {} } }, /a\.txt does not say where it is from/)
  })
})

describe('the finished list', () => {
  const made = [
    entry(item()).entry,
    entry(item({ name: 'other', lines: ['Copyright 2011 Bob'] })).entry,
  ]
  it('must have each required part with its own line', () => {
    const required = [['example', /2020 Ann/]]
    assert.deepEqual(missingParts(made, required), [])
    assert.match(missingParts(made, [['example', /2020 Cy/]])[0], /^example is missing/)
    assert.match(missingParts(made, [['gone', /2020 Ann/]])[0], /^gone is missing/)
  })
  it('stores a repeated text once', () => {
    const list = pack(made, 'print')
    assert.equal(list.texts.length, 1)
    assert.deepEqual(
      list.entries.map((e) => e.texts),
      [[0], [0]],
    )
  })
  it('reads well as a text file', () => {
    const text = asText(made)
    assert.match(text, /Not every part is in every version/)
    assert.match(text, /example 1\.2\.0\nLicence: MIT\nIn the version for: Linux/)
    assert.match(text, /Copyright \(c\) 2020 Ann/)
    assert.match(text, /Copyright lines in its source files:\n {2}Copyright 2011 Bob/)
  })
})
