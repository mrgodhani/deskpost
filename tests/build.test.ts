import { build, type Plugin } from 'vite'
import { afterEach, describe, expect, it, vi } from 'vitest'

/** Builds an app that consists of this code only, with the real configuration. */
async function bundle(code: string) {
  const entry: Plugin = {
    name: 'entry',
    resolveId: (id) => (id === 'entry' ? '\0entry' : null),
    load: (id) => (id === '\0entry' ? code : null),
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
