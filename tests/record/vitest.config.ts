import { defineConfig } from 'vitest/config'
import base from '../../vite.config'

/** Runs the recorder beside this file, which `pnpm test` leaves alone. */
export default defineConfig({
  ...base,
  test: { ...base.test, include: ['tests/record/replies.ts'] },
})
