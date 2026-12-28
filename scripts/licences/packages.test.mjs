import assert from 'node:assert/strict'
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { after, describe, it } from 'node:test'
import { interfaceParts, packageOf, styleImports } from './interface.mjs'
import { buildOnly, readTree } from './packages.mjs'

describe('Rust packages', () => {
  it('reads what cargo tree prints', () =>
    assert.deepEqual(
      [...readTree('app v0.1.0 (/src)\nserde v1.0.2\nserde v1.0.2 (*)\nsql v4.2.0+x-1\n')],
      ['app 0.1.0', 'serde 1.0.2', 'sql 4.2.0+x-1'],
    ))
  it('tells what only builds from what ships', () => {
    const kinds = { build: [{ kind: 'build' }], normal: [{ kind: null }], dev: [{ kind: 'dev' }] }
    const graph = {
      app: { lib: 'normal', script: 'build', macro: 'normal', check: 'dev' },
      lib: {},
      script: { helper: 'normal', lib: 'normal' },
      helper: {},
      macro: { syntax: 'normal' },
      syntax: {},
      check: {},
    }
    const metadata = {
      packages: Object.keys(graph).map((name) => ({
        id: name,
        name,
        version: '1.0.0',
        targets: [{ kind: [name === 'macro' ? 'proc-macro' : 'lib'] }],
      })),
      resolve: {
        nodes: Object.entries(graph).map(([id, deps]) => ({
          id,
          deps: Object.entries(deps).map(([pkg, kind]) => ({ pkg, dep_kinds: kinds[kind] })),
        })),
      },
    }
    assert.deepEqual([...buildOnly(metadata, new Set(['app 1.0.0', 'lib 1.0.0']))].sort(), [
      'helper 1.0.0',
      'macro 1.0.0',
      'script 1.0.0',
      'syntax 1.0.0',
    ])
  })
})

describe('interface packages', () => {
  const root = mkdtempSync(join(tmpdir(), 'licences-'))
  after(() => rmSync(root, { recursive: true }))
  const at = join(root, 'node_modules/.pnpm/@a+b@1.0.0/node_modules/@a/b')
  mkdirSync(join(at, 'inner'), { recursive: true })
  writeFileSync(join(at, 'package.json'), '{"version":"1.0.0","license":"MIT"}')
  writeFileSync(join(at, 'LICENSE'), 'Copyright (c) 2020 Ann\n# Others\nCopyright 2021 Bob')
  writeFileSync(join(at, 'inner/helper.js'), '/***\nCopyright (c) Cy.\n***/ code() /* more */')

  it('reads each reviewed one that is installed', () => {
    const { items, problems } = interfaceParts(root, {
      '@a/b': { until: '# Others' },
      helper: { inside: '@a/b', comment: 'inner/helper.js', licence: '0BSD' },
    })
    assert.deepEqual(problems, [])
    assert.deepEqual(
      items.map((i) => [i.name, i.version, i.licence, i.texts.map((t) => t.text)]),
      [
        ['@a/b', '1.0.0', 'MIT', ['Copyright (c) 2020 Ann\n']],
        ['helper', 'in @a/b 1.0.0', '0BSD', ['Copyright (c) Cy.']],
      ],
    )
  })
  it('stops for one that is not installed', () =>
    assert.match(interfaceParts(root, { gone: {} }).problems[0], /^gone is not installed/))

  it('knows where built code is from', () => {
    const reviewed = { helper: { inside: '@a/b', comment: 'inner/helper.js' } }
    const from = (id) => packageOf(id, reviewed)
    assert.equal(from('/x/node_modules/.pnpm/@a+b@1/node_modules/@a/b/dist/i.js?v=1'), '@a/b')
    assert.equal(from('C:\\x\\node_modules\\vue\\index.js'), 'vue')
    assert.equal(from('/x/node_modules/@a/b/inner/helper.js'), 'helper')
    assert.equal(from('\0vite/preload-helper.js'), 'vite')
    assert.equal(from('\0rolldown/runtime.js'), 'rolldown')
    assert.equal(from('\0other-tool/x.js'), 'the helper "other-tool/x.js"')
    assert.equal(from('/x/src/App.vue'), null)
  })
  it('reads what styles import', () =>
    assert.deepEqual(
      styleImports(
        "@import 'tailwindcss';\n@import \"@a/b/wght.css\";\n@plugin 'c/d';\n@import './own.css';",
      ),
      ['tailwindcss', '@a/b', 'c'],
    ))
})
