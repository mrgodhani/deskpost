// Runs the Mac scripts with the real Tauri and Apple's real tools, but without a
// certificate. A small program takes the place of Sortwren's, and all of it happens
// in a temporary folder. Needs a Mac, Cargo, and the packages:
//   pnpm install --frozen-lockfile --ignore-scripts
//   node --test .github/scripts/macos-tools.test.mjs
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import {
  chmodSync,
  copyFileSync,
  cpSync,
  existsSync,
  readFileSync,
  readdirSync,
  rmSync,
  statSync,
  symlinkSync,
} from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { HELPER, PROGRAMS, RELEASE, fileNames, releaseVersion } from './macos-shared.mjs'
import { project } from './testing/stand-ins.mjs'

const root = fileURLToPath(new URL('../../', import.meta.url))
const skip = process.platform !== 'darwin' && 'needs the tools of macOS'

/** The files of a real build on this computer, which this test must not touch. */
function ownTarget() {
  const folder = join(root, RELEASE)
  if (!existsSync(folder)) return 'none'
  return readdirSync(folder).map((name) => [name, statSync(join(folder, name)).mtimeMs])
}

/** The real project, with a stub where each compiled program would be. */
function stubProject(t) {
  const made = project(t)
  const path = (name) => join(made.folder, name)
  for (const name of ['package.json', 'Cargo.toml', 'Cargo.lock', 'crates', 'src-tauri']) {
    cpSync(join(root, name), path(name), { recursive: true })
  }
  symlinkSync(join(root, 'node_modules'), path('node_modules'))

  const real = (command, ...args) => {
    const { status, stdout, stderr } = spawnSync(command, args, { encoding: 'utf8' })
    assert.equal(status, 0, `${command}: ${stderr}`)
    return stdout
  }
  const source = made.write('stub.c', 'int main(void) { return 0; }\n')
  const both = ['-arch', 'arm64', '-arch', 'x86_64', '-mmacosx-version-min=13.3']
  for (const name of PROGRAMS) {
    const program = made.write(`${RELEASE}/${name}`, '')
    real('xcrun', 'clang', ...both, '-o', program, source)
    // As it comes out of GitHub's artifact.
    chmodSync(program, 0o644)
  }

  // Without CI, Tauri asks the Finder to arrange the window of the disk image.
  const env = { CI: 'true', PATH: process.env.PATH }
  const run = (script, more = {}) => made.run(script, { ...more, env: { ...env, ...more.env } })
  return { path, real, run, write: made.write }
}

/** What the app that Tauri packed says about its version. */
const packedVersion = ({ path, real }) => {
  const plist = path(`${RELEASE}/bundle/macos/Sortwren.app/Contents/Info.plist`)
  return real('plutil', '-extract', 'CFBundleShortVersionString', 'raw', plist).trim()
}

const passes = ({ status, stdout, stderr }) => assert.equal(status, 0, stdout + stderr)

test('packs, archives and checks a stub, and refuses it as a signed app', { skip }, (t) => {
  const before = ownTarget()
  const { path, real, run } = stubProject(t)
  const names = fileNames(releaseVersion({}, readFileSync(join(root, 'package.json'), 'utf8')))
  const [image, unsigned, archive] = [names.image, names.unsigned, names.archive].map(
    (name) => `out/${name}`,
  )

  passes(run('macos-bundle.mjs'))
  assert.deepEqual(readdirSync(path('out')), [names.unsigned])
  passes(run('macos-check.mjs', { args: [unsigned] }))

  copyFileSync(path(unsigned), path(image))
  const packed = path(`${RELEASE}/bundle/macos/Sortwren.app`)
  // Tauri packed the helper beside the program, and both can start.
  assert.deepEqual(readdirSync(join(packed, 'Contents/MacOS')).toSorted(), PROGRAMS)
  for (const name of PROGRAMS) {
    assert.equal(statSync(join(packed, 'Contents/MacOS', name)).mode & 0o777, 0o755, name)
  }
  for (const file of [packed, join(packed, 'Contents/Info.plist')]) {
    real('xattr', '-w', 'com.example.note', 'text', file)
  }
  passes(run('macos-archive.mjs'))
  assert.doesNotMatch(real('tar', '--options', '!mac-ext', '-tzf', path(archive)), /\._/)

  const refused = run('macos-check.mjs', {
    args: [image, archive],
    env: { APPLE_TEAM_ID: 'ABCDE12345' },
  })
  assert.equal(refused.status, 1)
  // Nothing about the architectures, the permission, the version or the identifier,
  // and no entitlements or difference between the two apps either. The helper is
  // signed like the program: with the hardened runtime, and here by no team.
  const app = (where) => [
    ...['arm64', 'x86_64'].flatMap((architecture) => [
      `${where} (${architecture}): Signed by team not set`,
      `${where} (${architecture}): No secure timestamp`,
      `${where} (${architecture}): The helper ${HELPER}: Signed by team not set`,
      `${where} (${architecture}): The helper ${HELPER}: No secure timestamp`,
    ]),
    `${where}: No valid ticket`,
    `${where}: Gatekeeper`,
  ]
  const expected = [
    'The disk image: Signed by team none',
    'The disk image: No secure timestamp',
    'The disk image: The signature is not valid',
    'The disk image: No valid ticket',
    'The disk image: Gatekeeper',
    ...app('The app in the disk image'),
    ...app('The app in the update archive'),
  ]
  const problems = refused.stderr.trim().split('\n')
  assert.equal(problems.length, expected.length, refused.stderr)
  expected.forEach((start, index) =>
    assert.ok(problems[index].startsWith(`::error::${start}`), `${start}\n${problems[index]}`),
  )

  assert.deepEqual(ownTarget(), before)
})

test('packs a rehearsal with the version of its own configuration', { skip }, (t) => {
  const stub = stubProject(t)
  stub.write('rehearsal.json', '{"version":"99.0.1"}')
  passes(stub.run('macos-bundle.mjs', { args: ['--config', 'rehearsal.json'] }))
  assert.deepEqual(readdirSync(stub.path('out')), ['Sortwren_99.0.1_universal-unsigned.dmg'])
  assert.equal(packedVersion(stub), '99.0.1')
})

test('packs nothing without the helper, and says which program is missing', { skip }, (t) => {
  const stub = stubProject(t)
  rmSync(stub.path(`${RELEASE}/${HELPER}`))
  const { status, stderr } = stub.run('macos-bundle.mjs')
  assert.equal(status, 1)
  assert.match(stderr, new RegExp(`^::error::There is no ${RELEASE}/${HELPER}\\. Compile it first`))
  assert.equal(existsSync(stub.path('out')), false)
  assert.equal(existsSync(stub.path(`${RELEASE}/bundle`)), false)
})
