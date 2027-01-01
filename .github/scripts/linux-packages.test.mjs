// What the packages for Linux and for the stores carry. clean-deb.sh runs on a
// small package made here, where dpkg-deb exists. The store scripts are read as
// text: they need snap and Windows, and must stay without the helper.
// Run with: node --test .github/scripts/linux-packages.test.mjs
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { dirname, join } from 'node:path'
import { test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { HELPER, PROGRAMS } from './macos-shared.mjs'

const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8')
const script = fileURLToPath(new URL('../../packaging/linux/clean-deb.sh', import.meta.url))
// A Mac has no dpkg-deb. CI runs these tests on Ubuntu, as the release runs the script.
const skip = spawnSync('dpkg-deb', ['--version']).status !== 0 && 'needs dpkg-deb'

const PLUGIN = 'usr/lib/Deskpost/gstreamer-1.0/libgsttauriasset.so'
const CONTROL = `Package: deskpost
Version: 1.2.0
Architecture: amd64
Maintainer: Example
Installed-Size: 1
Description: Mail
`
/** What Tauri puts into the .deb, each with its mode. */
const TAURI = {
  'usr/bin/deskpost': ['the app', 0o755],
  'usr/bin/deskpost-mcp': ['the helper', 0o755],
  [PLUGIN]: ['a media plugin', 0o644],
  'usr/share/applications/Deskpost.desktop': ['[Desktop Entry]\n', 0o644],
  'usr/share/doc/deskpost/copyright': ['Licences of other software\n', 0o644],
  'usr/share/icons/hicolor/32x32/apps/deskpost.png': ['a picture', 0o644],
}

const sh = (command, args, options = {}) => {
  const { status, stdout, stderr } = spawnSync(command, args, { encoding: 'utf8', ...options })
  return { status, stdout, log: stdout + stderr }
}

/** Makes a package from `files`, cleans it, and lists what is in it afterwards. */
function cleaned(t, files, env = {}) {
  const folder = mkdtempSync(join(tmpdir(), 'deskpost-deb-'))
  t.after(() => rmSync(folder, { recursive: true, force: true }))
  const root = join(folder, 'root')
  const put = (path, text, mode) => {
    mkdirSync(dirname(join(root, path)), { recursive: true })
    writeFileSync(join(root, path), text)
    chmodSync(join(root, path), mode)
  }
  put('DEBIAN/control', CONTROL, 0o644)
  for (const [path, [text, mode]] of Object.entries(files)) put(path, text, mode)
  const deb = join(folder, 'deskpost.deb')
  const build = sh('dpkg-deb', ['--root-owner-group', '--build', root, deb])
  assert.equal(build.status, 0, build.log)
  const before = readFileSync(deb)

  const { status, log } = sh(script, [deb], { env: { PATH: process.env.PATH, ...env } })
  const list = sh('dpkg-deb', ['--contents', deb]).stdout.trim().split('\n')
  const inside = Object.fromEntries(
    list
      .map((line) => line.split(/\s+/))
      .filter(([mode]) => !mode.startsWith('d'))
      .map(([mode, owner, , , , path]) => [path.replace(/^\.\//, ''), `${mode} ${owner}`]),
  )
  const field = (name) => sh('dpkg-deb', ['-f', deb, name]).stdout.trim()
  const sums = sh('dpkg-deb', ['--info', deb, 'md5sums']).stdout
  return { status, log, inside, field, sums, unchanged: before.equals(readFileSync(deb)) }
}

test('the .deb keeps the app and the helper, and loses only the media plugin', { skip }, (t) => {
  const { status, log, inside, field, sums, unchanged } = cleaned(t, TAURI)
  assert.equal(status, 0, log)
  assert.match(log, /deskpost\.deb is ready\.$/m)
  assert.equal(unchanged, false)
  const expected = Object.keys(TAURI).filter((path) => path !== PLUGIN)
  assert.deepEqual(Object.keys(inside).toSorted(), expected.toSorted())
  for (const program of PROGRAMS) {
    assert.equal(inside[`usr/bin/${program}`], '-rwxr-xr-x root/root', program)
  }
  // The checksums and the size are made again, for the files that are left.
  assert.deepEqual(
    sums
      .trim()
      .split('\n')
      .map((line) => line.split(/\s+/)[1])
      .toSorted(),
    expected.toSorted(),
  )
  assert.match(field('Installed-Size'), /^[1-9]\d*$/)
  assert.equal(field('Version'), '1.2.0')
})

test('stops at a package without one of the two programs, and names it', { skip }, (t) => {
  for (const program of PROGRAMS) {
    const files = { ...TAURI }
    delete files[`usr/bin/${program}`]
    const { status, log, unchanged } = cleaned(t, files)
    assert.equal(status, 1, program)
    assert.match(log, new RegExp(`deskpost\\.deb has no usr/bin/${program}\\. See packaging/`))
    assert.equal(unchanged, true, 'a package that was refused stays as it was')
  }
})

test('stops at a program that cannot start, or that others can change', { skip }, (t) => {
  for (const mode of [0o644, 0o775, 0o4755]) {
    const files = { ...TAURI, [`usr/bin/${HELPER}`]: ['the helper', mode] }
    const { status, log, unchanged } = cleaned(t, files)
    assert.equal(status, 1, mode.toString(8))
    assert.match(log, /usr\/bin\/deskpost-mcp in \S+ is not a program that everyone can start/)
    assert.equal(unchanged, true)
  }
})

test('still stops at any file that nobody has reviewed, and names each', { skip }, (t) => {
  const strangers = ['usr/bin/deskpost-mcp2', 'usr/bin/other', 'usr/lib/Deskpost/libmore.so']
  for (const stranger of strangers) {
    const { status, log, unchanged } = cleaned(t, { ...TAURI, [stranger]: ['more', 0o755] })
    assert.equal(status, 1, stranger)
    assert.match(log, new RegExp(`has files that nobody has reviewed: ${stranger}\\.`))
    assert.equal(unchanged, true)
  }
  const two = cleaned(t, { ...TAURI, 'usr/bin/a': ['a', 0o755], 'usr/bin/b': ['b', 0o755] })
  assert.match(two.log, /reviewed: usr\/bin\/a, usr\/bin\/b\./)
})

test(
  'stops without the media plugin or the list of licences, and marks it for GitHub',
  { skip },
  (t) => {
    const noPlugin = { ...TAURI }
    delete noPlugin[PLUGIN]
    assert.match(cleaned(t, noPlugin).log, /^Tauri's media plugin is not at /)
    const noList = { ...TAURI }
    delete noList['usr/share/doc/deskpost/copyright']
    assert.match(cleaned(t, noList).log, /has no list of licences\./)
    const wrong = { ...TAURI, 'usr/share/doc/deskpost/copyright': ['MIT\n', 0o644] }
    assert.match(cleaned(t, wrong).log, /is not the right file\./)
    assert.match(cleaned(t, noPlugin, { CI: 'true' }).log, /^::error::Tauri's media plugin/)
  },
)

test('the release cleans the .deb before anything else takes it', () => {
  const workflow = read('.github/workflows/release.yml')
  const linux = workflow.split(/^(?= {2}[\w-]+:$)/m).find((job) => job.startsWith('  linux:\n'))
  const order = [
    'run: pnpm tauri build --bundles deb\n',
    'run: packaging/linux/clean-deb.sh target/release/bundle/deb/*.deb\n',
    'mv target/release/bundle/deb/*.deb out/',
    'actions/upload-artifact@',
  ].map((text) => linux.indexOf(text))
  assert.ok(!order.includes(-1), `${order}`)
  assert.deepEqual(
    order,
    order.toSorted((one, other) => one - other),
  )
})

test('the snap takes only the app from the .deb, so it has no helper', () => {
  const pack = read('packaging/linux/pack-snap.sh')
  const taken = [...pack.matchAll(/"\$work\/deb\/([^"]+)"/g)].map(([, path]) => path)
  assert.deepEqual(taken, ['usr/bin/deskpost', 'usr/share/doc/deskpost/copyright'])
  // Nothing copies a folder of the .deb as a whole.
  assert.doesNotMatch(pack, /cp |rsync|\$work\/deb\/?"? "\$root/)
  assert.match(pack, /^"\$here\/check-snap\.sh" "\$file"$/m)

  const check = read('packaging/linux/check-snap.sh')
  const [, reviewed] = /^files='([^']+)'$/m.exec(check)
  // It is compared as one text with a sorted list, so a new name can need a new place.
  assert.deepEqual(reviewed.split('\n'), reviewed.split('\n').toSorted())
  assert.deepEqual(
    reviewed.split('\n').filter((path) => path.startsWith('usr/bin/')),
    ['usr/bin/deskpost'],
  )
  assert.match(check, /^\[ "\$found" = "\$files" \] \|\| stop /m)
  // One app entry, and no other command that a person or an agent could start.
  assert.deepEqual(check.match(/\bapps: \S+ command: .*$/gm), [
    'apps: deskpost: command: usr/bin/deskpost',
  ])
  for (const file of ['pack-snap.sh', 'check-snap.sh', 'try-snap.sh', 'snap/snap.yaml']) {
    assert.doesNotMatch(read(`packaging/linux/${file}`), /mcp/i, file)
  }
})

test('the MSIX takes only the app, so the Store package has no helper', () => {
  const pack = read('packaging/windows/pack-msix.ps1')
  const copied = pack.match(/^.*\bCopy-Item\b.*$/gm).map((line) => line.trim())
  assert.deepEqual(copied, [
    "Copy-Item $Executable (Join-Path $layout 'deskpost.exe')",
    'Copy-Item (Join-Path $icons "$icon.png") $assets',
  ])
  assert.match(pack, /\$Executable = Join-Path \$root 'target\/release\/deskpost\.exe'/)
  const manifest = read('packaging/windows/AppxManifest.template.xml')
  for (const [name, text] of Object.entries({ pack, manifest })) {
    assert.doesNotMatch(text, /mcp/i, name)
  }
  // An alias would let an agent start a program of the package by name.
  assert.doesNotMatch(manifest, /ExecutionAlias/i)
  assert.deepEqual(manifest.match(/Executable="[^"]*"/g), ['Executable="deskpost.exe"'])
})

test('docs/release.md has the hand checks for the helper and for each agent with a command', () => {
  const guide = read('docs/release.md')
  const [, checks] = guide.split(/^### Agent access$/m)
  assert.ok(checks, 'no part "Agent access" under the smoke test')
  const byHand = checks.split(/^## /m)[0]
  for (const path of [
    '/Applications/Deskpost.app/Contents/MacOS/deskpost-mcp',
    '/usr/bin/deskpost-mcp',
  ]) {
    assert.ok(byHand.includes(path), path)
  }
  // The agents that Settings offers a ready command for.
  const kinds = read('src/components/settings/agents/command.ts')
  const names = [...kinds.matchAll(/\{ id: '(\w+)', name: '([^']+)' \}/g)]
    .filter(([, id]) => id !== 'other')
    .map(([, , name]) => name)
  assert.deepEqual(names, ['Claude Code', 'Codex', 'Cursor'])
  for (const name of names) assert.ok(byHand.includes(name), name)
  for (const step of [/search/, /read/, /Undo/, /draft/, /notarised/]) assert.match(byHand, step)
  assert.match(guide, /^### The privacy form and agent access$/m)
})
