// Programs that take the place of Apple's in the tests. Not a script of the
// release, so it sits in a folder of its own.
import { spawnSync } from 'node:child_process'
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { delimiter, dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

/**
 * Makes a project folder with `package.json`, and a program for each name in
 * `programs`, given as shell code. They come first on the PATH and write down
 * how they were called. The folder goes away with the test.
 */
export function project(t, { version = '1.2.0', programs = {} } = {}) {
  const folder = realpathSync(mkdtempSync(join(tmpdir(), 'deskpost-test-')))
  t.after(() => rmSync(folder, { recursive: true, force: true }))
  const calls = join(folder, 'calls.log')

  const write = (path, text, mode) => {
    const file = join(folder, path)
    mkdirSync(dirname(file), { recursive: true })
    writeFileSync(file, text, { mode })
    return file
  }
  const program = (path, body) =>
    write(
      path,
      `#!/bin/sh\necho "\${0##*/} $*" >> '${calls}'\nproject='${folder}'\n${body}\n`,
      0o755,
    )

  write('calls.log', '')
  write('package.json', JSON.stringify({ version }))
  for (const [name, body] of Object.entries(programs)) program(`bin/${name}`, body)
  write('bin/xcrun', '#!/bin/sh\nexec "$@"\n', 0o755)

  // Nothing of the computer that runs the tests may decide how they end.
  const inherited = Object.entries(process.env).filter(([name]) => !/^(APPLE|GITHUB)_/.test(name))
  const env = {
    ...Object.fromEntries(inherited),
    CI: '',
    TMPDIR: write('tmp/.keep', '').replace(/\/\.keep$/, ''),
    PATH: join(folder, 'bin') + delimiter + process.env.PATH,
  }
  return {
    folder,
    env,
    write,
    program,
    calls: () => readFileSync(calls, 'utf8').split('\n').filter(Boolean),
    /** Starts a script as the workflow does. */
    run: (script, { args = [], env: more = {} } = {}) =>
      spawnSync(
        process.execPath,
        [fileURLToPath(new URL(`../${script}`, import.meta.url)), ...args],
        {
          cwd: folder,
          encoding: 'utf8',
          env: { ...env, ...more },
        },
      ),
  }
}

export function running(pid) {
  try {
    return process.kill(Number(pid), 0)
  } catch {
    return false
  }
}

/** Uses no timer, because a test may have replaced them. */
export async function until(condition) {
  const end = performance.now() + 10_000
  while (!condition()) {
    if (performance.now() > end) throw new Error(`Waited in vain for: ${condition}`)
    await new Promise((resolve) => setImmediate(resolve))
  }
}
