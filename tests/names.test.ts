import { execFileSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { expect, it } from 'vitest'

/**
 * The names that cannot change once people have the app. Another identifier hides their mail and
 * passwords, another address ends their updates, and another helper or key cuts off their agents.
 * They are in pieces here, so that a search and replace cannot change them on both sides.
 */
const name = ['desk', 'post'].join('')
const Name = ['Desk', 'post'].join('')
const identifier = ['app', name, 'desktop'].join('.')
const before = ['sort', 'wren'].join('')

const read = (path: string) => readFileSync(path, 'utf8')
/** What the first group finds. */
const found = (path: string, pattern: RegExp) => pattern.exec(read(path))?.[1]

it('keeps where mail and passwords are, and where updates come from', () => {
  const config = JSON.parse(read('src-tauri/tauri.conf.json'))
  expect(config.productName).toBe(Name)
  expect(config.identifier).toBe(identifier)
  expect(config.plugins.updater.endpoints).toEqual([
    `https://github.com/mrgodhani/${name}/releases/latest/download/latest.json`,
  ])
  expect(found('src-tauri/src/vault.rs', /^const SERVICE: &str = "(.+)";$/m)).toBe(identifier)
  expect(found('.github/scripts/macos-check.mjs', /^const IDENTIFIER = '(.+)'$/m)).toBe(identifier)
})

it('keeps the names of the snap', () => {
  const snap = 'packaging/linux/snap'
  expect(found(`${snap}/snap.yaml`, /^name: (.+)$/m)).toBe(name)
  expect(found(`${snap}/snap.yaml`, /^ {4}name: (.+)\.SingleInstance$/m)).toBe(identifier)
  const kept = read(`${snap}/snapshots.yaml`).match(/data\/[^/]+\//g)
  expect(new Set(kept)).toEqual(new Set([`data/${identifier}/`]))
})

it('keeps what an agent was set up with', () => {
  const helper = `src-tauri/src/bin/${name}-mcp.rs`
  expect(found(helper, /^const KEY: &str = "(.+)";$/m)).toBe(`${name.toUpperCase()}_AGENT_KEY`)
  const keys = 'crates/core/src/store/agents.rs'
  expect(found(keys, /^const KEY_PREFIX: &str = "(.+)";$/m)).toBe(`${name}_agent_`)
})

it('says the old name only where it is about the old app', () => {
  const files = execFileSync('git', ['grep', '-liI', before], { encoding: 'utf8' })
  expect(files.trim().split('\n')).toEqual([
    'CHANGELOG.md',
    'CLAUDE.md',
    'PRODUCT.md',
    'README.md',
    'SECURITY.md',
    'brand/README.md',
    'docs/architecture.md',
    'docs/privacy.md',
    'docs/release.md',
    'src-tauri/src/lib.rs',
    'src-tauri/src/tests/app.rs',
  ])
})

it('draws the logo everywhere as brand/ does', () => {
  const paths = (file: string) => [...read(file).matchAll(/\sd="([^"]+)"/g)].map(([, d]) => d)
  const mark = paths('brand/mark.svg')
  const lockup = paths('brand/lockup-light.svg')
  expect(mark).toHaveLength(2)
  expect(lockup).toHaveLength(3)
  expect(paths('brand/lockup-dark.svg')).toEqual(lockup)
  expect(paths('src/components/ui/Logo.vue')).toEqual([...lockup, ...mark])
  for (const icon of ['brand/icon.svg', 'brand/icon-macos.svg', 'public/favicon.svg'])
    expect(paths(icon), icon).toEqual(mark)
  for (const picture of ['light', 'dark'])
    expect(paths(`docs/images/mail-path-${picture}.svg`)).toEqual(expect.arrayContaining(mark))
})
