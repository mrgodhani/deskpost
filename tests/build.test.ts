import { cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { build, type Plugin, type Rolldown } from 'vite'
import { afterAll, afterEach, describe, expect, it, vi } from 'vitest'
import { fingerprint } from '../scripts/licences/make.mjs'
import { licences } from '../scripts/licences/vite.mjs'

/** Builds an app that consists of this code only, with the real configuration. */
async function bundle(code: string) {
  const entry: Plugin = {
    name: 'entry',
    resolveId: (id) => (id === 'entry' ? '/entry.js' : null),
    load: (id) => (id === '/entry.js' ? code : null),
  }
  // Vitest says "test" here, which would count as the dev server.
  vi.stubEnv('NODE_ENV', 'production')
  await build({
    plugins: [entry],
    logLevel: 'silent',
    build: { write: false, rollupOptions: { input: 'entry' } },
  })
  return 'built'
}

describe('building the app', () => {
  afterEach(() => void vi.unstubAllEnvs())
  it('stops when invented mail would end up in it', async () => {
    const code = "import('/src/lib/sample/backend.ts').then(console.log)"
    await expect(bundle(code)).rejects.toThrow(/src\/lib\/sample\/.*development and tests/s)
  })
  it('allows code that uses it on the dev server only', async () => {
    const code = "if (import.meta.env.DEV) import('/src/lib/sample/backend.ts').then(console.log)"
    await expect(bundle(code)).resolves.toBe('built')
  })
})

describe('the list of licences in a build', () => {
  const root = mkdtempSync(join(tmpdir(), 'build-'))
  const list = join(root, 'licences/notices.json')
  mkdirSync(join(root, 'scripts/licences'), { recursive: true })
  mkdirSync(join(root, 'licences'))
  for (const file of ['Cargo.lock', 'pnpm-lock.yaml', 'scripts/licences/choices.json'])
    cpSync(file, join(root, file))
  cpSync('scripts/licences/texts', join(root, 'scripts/licences/texts'), { recursive: true })
  afterAll(() => rmSync(root, { recursive: true }))
  afterEach(() => {
    rmSync(list, { force: true })
    vi.unstubAllEnvs()
  })

  /** Builds this code with only the plugin for licences, and returns the scripts. */
  async function scripts(code: string, files: Record<string, string> = {}) {
    const all: Record<string, string> = { '/entry.js': code, ...files }
    const made = await build({
      configFile: false,
      logLevel: 'silent',
      plugins: [
        {
          name: 'files',
          enforce: 'pre',
          resolveId: (id) => (id in all ? id : null),
          load: (id) => all[id] ?? null,
        },
        licences({ root }),
      ],
      build: { write: false, rollupOptions: { input: '/entry.js' } },
    })
    const { output } = (Array.isArray(made) ? made[0]! : made) as Rolldown.RolldownOutput
    return output.map((file) => (file.type === 'chunk' ? file.code : '')).join('\n')
  }
  const show = "import('virtual:licences').then(console.log)"
  const write = (madeFrom: string) =>
    writeFileSync(list, JSON.stringify({ madeFrom, texts: ['An invented text'], entries: [] }))
  const release = () => vi.stubEnv('TAURI_ENV_PLATFORM', 'linux')

  it('is there when it was made from what is in use', async () => {
    release()
    write(fingerprint(root))
    expect(await scripts(show)).toContain('An invented text')
  })
  it('must be there in a release', async () => {
    release()
    await expect(scripts(show)).rejects.toThrow(/There is no list of licences.*pnpm notices/)
  })
  it('must not be an old one in a release', async () => {
    release()
    write('something else')
    await expect(scripts(show)).rejects.toThrow(/older than the packages/)
  })
  it('may be missing or old in a development build', async () => {
    expect(await scripts(show)).toContain('null')
    write('something else')
    expect(await scripts(show)).not.toContain('An invented text')
    release()
    vi.stubEnv('TAURI_ENV_DEBUG', 'true')
    expect(await scripts(show)).not.toContain('An invented text')
  })
  it.each([
    ['a script', '/x/node_modules/left-pad/index.js', 'left-pad'],
    ['helper code', '\0some-tool/helper.js', 'some-tool'],
    ['a style', '/x/node_modules/@some/css/index.css', '@some/css'],
  ])('stops at %s that nobody reviewed', async (_, id, name) => {
    const code = `import * as found from ${JSON.stringify(id)}; console.log(found)`
    const content = id.endsWith('.css') ? 'a{color:red}' : 'export const a = Math.random()'
    await expect(scripts(code, { [id]: content })).rejects.toThrow(name)
  })
  it('stops at a style that our own styles import', async () => {
    const own = join(root, 'own.css')
    writeFileSync(own, "@import 'some-theme/dark.css';")
    // The import is resolved as the Tailwind plugin does it, before this one can see it.
    const code = `import ${JSON.stringify(own)}`
    await expect(scripts(code, { [own]: 'a{color:red}' })).rejects.toThrow('some-theme')
  })
  it('lets a reviewed one pass', async () => {
    const id = '/x/node_modules/pinia/index.js'
    const code = `import { a } from ${JSON.stringify(id)}; console.log(a)`
    await expect(scripts(code, { [id]: 'export const a = 1' })).resolves.toBeTruthy()
  })
})
