import assert from 'node:assert/strict'
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { after, describe, it } from 'node:test'
import { blank, copyrightLines, identify, readTexts, statements } from './texts.mjs'

const root = mkdtempSync(join(tmpdir(), 'licences-'))
after(() => rmSync(root, { recursive: true }))
let count = 0
function folder(files) {
  const at = join(root, String(count++))
  for (const [path, text] of Object.entries(files)) {
    mkdirSync(dirname(join(at, path)), { recursive: true })
    writeFileSync(join(at, path), text)
  }
  return at
}
const own = (file) => readFileSync(new URL(`texts/${file}`, import.meta.url), 'utf8')
const paths = (found) => found.texts.map((t) => t.path)

describe('finding licence texts', () => {
  it('looks in deeper folders, and copies them unchanged', () => {
    const text = '  Copyright 2020  Ann\r\n\ttabs and  spaces \n'
    const at = folder({
      'LICENSE-MIT': text,
      'src/part/LICENSE': 'b',
      'LICENSES/ISC.txt': 'c',
      'vendor/x/COPYING': 'd',
      'src/licence.rs': 'fn licence() {}',
      'tests/LICENSE': 'not shipped',
      'README.md': 'no licence',
    })
    const found = readTexts(at)
    assert.deepEqual(paths(found), [
      'LICENSE-MIT',
      'LICENSES/ISC.txt',
      'src/part/LICENSE',
      'vendor/x/COPYING',
    ])
    assert.equal(found.texts[0].text, text)
    assert.deepEqual(paths(readTexts(at, { skip: ['vendor/', 'LICENSES/'] })), [
      'LICENSE-MIT',
      'src/part/LICENSE',
    ])
    assert.deepEqual(paths(readTexts(at, { only: ['vendor/'] })), ['vendor/x/COPYING'])
  })
  it('finds copyright lines in source files that no licence text has', () => {
    const at = folder({
      LICENSE: 'Copyright (c) 2020 Ann',
      'src/a.rs': '// Copyright (c) 2020 Ann\n// Copyright 2011 Bob. See the COPYRIGHT\nlet a = 1;',
      'src/b.c': '/*\n * Portions copyright (c) 2015, Cy\n */',
      'src/c.rs': 'let s = "Copyright 2000 a string";',
      'tests/d.rs': '// Copyright 2001 Not Shipped',
    })
    assert.deepEqual(readTexts(at).lines, [
      'Copyright 2011 Bob.',
      'Portions copyright (c) 2015, Cy',
    ])
  })
})

describe('reading copyright lines', () => {
  it('joins one that goes on in the next line', () =>
    assert.deepEqual(statements('// It is Copyright (c) 2017\n// Ann Example.\ncode'), [
      'It is Copyright (c) 2017 Ann Example.',
    ]))
  it('reads the form for machines', () =>
    assert.deepEqual(statements(' * SPDX-FileCopyrightText: 2026 Ann'), [
      'SPDX-FileCopyrightText: 2026 Ann',
    ]))
  it('leaves out talk about copyright and blanks', () =>
    assert.deepEqual(
      statements('// the copyright notice above\n// Copyright [yyyy] [name of copyright owner]'),
      [],
    ))
  it('does not count the sample in the Apache licence', () => {
    assert.deepEqual(copyrightLines(own('Apache-2.0.txt')), [])
    assert.deepEqual(copyrightLines(own('rust/rust.txt')), [
      'Copyright (c) The Rust Project Contributors',
    ])
  })
})

describe('checking a text', () => {
  it('finds a blank', () => {
    for (const gap of ['<year>', '[fullname]', '<copyright holders>', '{yyyy}', '[YEAR]']) {
      assert.equal(blank(`Copyright (c) ${gap}`), gap)
    }
    assert.equal(blank('Copyright (c) 2020 Ann <ann@example.org>'), null)
  })
  it('allows the blanks of the sample notices only', () => {
    assert.match(own('Apache-2.0.txt'), /\[yyyy\]/)
    assert.equal(blank(own('Apache-2.0.txt')), null)
    assert.match(own('tao-w3c.txt'), /\[YEAR\]/)
    assert.equal(blank(own('tao-w3c.txt')), null)
    assert.equal(blank(`${own('Apache-2.0.txt')}\nCopyright [yyyy] me`), '[yyyy]')
  })
  it('knows a licence by its words, not by its file name', () => {
    assert.deepEqual(identify(own('MIT.txt')), ['MIT'])
    assert.deepEqual(identify(own('Apache-2.0.txt')), ['Apache-2.0'])
    assert.deepEqual(identify(own('alloc-stdlib.txt')), ['BSD-3-Clause'])
    assert.deepEqual(identify(own('webview2-loader.txt')), ['BSD-3-Clause'])
    assert.deepEqual(identify(own('futures-channel-vyukov.txt')), ['BSD-2-Clause'])
    assert.deepEqual(identify(own('rust/unicode.txt')), ['Unicode-3.0'])
    assert.deepEqual(identify('MIT OR Apache-2.0'), [])
  })
})
