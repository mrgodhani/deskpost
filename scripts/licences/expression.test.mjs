import assert from 'node:assert/strict'
import { describe, it } from 'node:test'
import { alternatives, choices } from './expression.mjs'

describe('reading a licence expression', () => {
  const cases = {
    MIT: [['MIT']],
    'MIT OR Apache-2.0': [['MIT'], ['Apache-2.0']],
    'MIT/Apache-2.0': [['MIT'], ['Apache-2.0']],
    'Apache-2.0 / MIT': [['Apache-2.0'], ['MIT']],
    'MIT AND ISC': [['MIT', 'ISC']],
    'MIT OR ISC AND Zlib': [['MIT'], ['ISC', 'Zlib']],
    '(MIT OR ISC) AND Zlib': [
      ['MIT', 'Zlib'],
      ['ISC', 'Zlib'],
    ],
    'ISC AND (Apache-2.0 OR ISC)': [['ISC', 'Apache-2.0'], ['ISC']],
    'Apache-2.0 WITH LLVM-exception OR MIT': [['Apache-2.0 WITH LLVM-exception'], ['MIT']],
  }
  for (const [expression, expected] of Object.entries(cases)) {
    it(expression, () => assert.deepEqual(alternatives(expression), expected))
  }
  for (const broken of [
    '',
    undefined,
    'MIT OR',
    'AND MIT',
    '(MIT',
    'MIT)',
    'MIT ISC',
    'MIT WITH',
  ]) {
    it(`stops at ${JSON.stringify(broken)}`, () =>
      assert.throws(() => alternatives(broken), /cannot be read/))
  }
})

describe('choosing a licence', () => {
  const best = (expression, options) => choices(expression, options)[0]
  it('prefers the shorter one, whatever the order', () => {
    assert.deepEqual(best('Apache-2.0 OR MIT'), ['MIT'])
    assert.deepEqual(best('MIT OR Apache-2.0'), ['MIT'])
  })
  it('never chooses the GPL', () => {
    assert.deepEqual(choices('GPL-2.0-only OR Apache-2.0'), [['Apache-2.0']])
    assert.throws(() => choices('GPL-2.0-only'), /GPL-2\.0-only is not on the list/)
    assert.throws(() => choices('MIT AND GPL-3.0-or-later'), /GPL-3\.0-or-later is not on the list/)
  })
  it('stops at copyleft and at limits on use', () => {
    for (const id of ['LGPL-2.1-only', 'AGPL-3.0-only', 'MPL-2.0', 'BUSL-1.1', 'CC-BY-NC-4.0']) {
      assert.throws(() => choices(id), /is not on the list/)
    }
  })
  it('stops at a licence that nobody has accepted', () => {
    assert.throws(() => choices('Made-Up-1.0'), /Made-Up-1\.0 is not on the list/)
    assert.throws(() => choices('GPL-3.0-only WITH LLVM-exception'), /is not on the list/)
  })
  it('accepts a further licence for one package only', () => {
    assert.throws(() => choices('MIT AND W3C-20150513'), /W3C-20150513 is not on the list/)
    assert.deepEqual(best('MIT AND W3C-20150513', { also: ['W3C-20150513'] }), [
      'MIT',
      'W3C-20150513',
    ])
  })
  it('accepts the font licence for fonts only', () => {
    assert.throws(() => choices('OFL-1.1'), /OFL-1\.1 is not on the list/)
    assert.deepEqual(best('OFL-1.1', { font: true }), ['OFL-1.1'])
  })
})
