// Runs before `tauri dev`. Uses the Deskpost dev server that is already
// running, if there is one, instead of failing because its port is taken.
import { spawn } from 'node:child_process'

const address = 'http://localhost:1420'

const page = await fetch(address, { signal: AbortSignal.timeout(3000) })
  .then((response) => response.text())
  .catch(() => null) // Nothing answers, so the port is free or Vite will say why not.

if (page?.includes('<title>Deskpost</title>')) {
  console.log(`Using the dev server that is already running at ${address}`)
} else {
  const vite = spawn(process.execPath, ['node_modules/vite/bin/vite.js'], { stdio: 'inherit' })
  for (const signal of ['SIGINT', 'SIGTERM', 'SIGHUP']) process.on(signal, () => vite.kill(signal))
  vite.on('exit', (code) => process.exit(code ?? 0))
}
