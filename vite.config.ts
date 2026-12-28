import tailwindcss from '@tailwindcss/vite'
import vue from '@vitejs/plugin-vue'
import { fileURLToPath, URL } from 'node:url'
import type { Plugin } from 'vite'
import { defineConfig } from 'vitest/config'
import { licences } from './scripts/licences/vite.mjs'

/** Invented mail must not reach anyone's app, so a build that contains it stops. */
const noSampleMail: Plugin = {
  name: 'no-sample-mail',
  apply: 'build',
  generateBundle(_, bundle) {
    const modules = Object.values(bundle).flatMap((file) =>
      file.type === 'chunk' ? file.moduleIds : file.originalFileNames,
    )
    const found = modules.find((id) => id.includes('src/lib/sample/'))
    if (found)
      this.error(
        `${found} would end up in the app. Sample mail is for development and tests only: ` +
          'import it behind import.meta.env.DEV.',
      )
  },
}

export default defineConfig({
  plugins: [vue(), tailwindcss(), noSampleMail, licences()],
  resolve: { alias: { '@': fileURLToPath(new URL('./src', import.meta.url)) } },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ['**/src-tauri/**', '**/crates/**', '**/target/**', '**/coverage/**'] },
  },
  // The list of licences is long, and loaded only when it is opened.
  build: { target: ['safari16.4', 'chrome111'], chunkSizeWarningLimit: 700 },
  test: {
    environment: 'jsdom',
    include: ['tests/**/*.test.ts'],
    setupFiles: ['tests/setup.ts'],
    coverage: {
      provider: 'v8',
      include: ['src/**/*.{ts,vue}'],
      exclude: ['src/main.ts', 'src/lib/types.ts'],
      thresholds: { lines: 80 },
    },
  },
})
