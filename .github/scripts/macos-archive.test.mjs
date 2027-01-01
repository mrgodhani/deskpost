// Run with: node --test .github/scripts/macos-archive.test.mjs
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { existsSync, readdirSync } from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'
import { archiveProblems, entryProblems } from './macos-archive.mjs'
import { project } from './testing/stand-ins.mjs'

const GOOD = ['Deskpost.app/', 'Deskpost.app/Contents/', 'Deskpost.app/Contents/Info.plist']
const IMAGE = 'out/Deskpost_1.2.0_universal.dmg'
const ARCHIVE = 'out/Deskpost_1.2.0_universal.app.tar.gz'

/** A signed image and its app, with a `tar` that finds `entries` in the archive it made. */
function packed(t, { entries = GOOD, tar } = {}) {
  const made = project(t, {
    programs: {
      tar:
        tar ??
        `case "$*" in
        *-czf*) echo "COPYFILE_DISABLE=$COPYFILE_DISABLE" >> "$project/calls.log"; echo a > ${ARCHIVE};;
        *) cat "$project/entries";;
      esac`,
    },
  })
  made.write('entries', entries.join('\n') + '\n')
  made.write(IMAGE, 'image')
  made.write(
    'target/universal-apple-darwin/release/bundle/macos/Deskpost.app/Contents/Info.plist',
    '',
  )
  return { ...made, out: () => readdirSync(join(made.folder, 'out')) }
}

test('calls tar with the options that keep Apple’s extra files out', (t) => {
  const { run, calls, folder } = packed(t)
  const { status, stderr } = run('macos-archive.mjs')
  assert.equal(stderr, '')
  assert.equal(status, 0)
  assert.deepEqual(calls(), [
    'tar --no-xattrs --no-mac-metadata --no-acls --no-fflags --uid 0 --gid 0 ' +
      `-czf ${ARCHIVE} -C target/universal-apple-darwin/release/bundle/macos Deskpost.app`,
    'COPYFILE_DISABLE=1',
    `tar --options !mac-ext -tzf ${ARCHIVE}`,
  ])
  assert.ok(existsSync(join(folder, ARCHIVE)))
})

test('an unsigned build gets no archive', (t) => {
  const { run, calls, write } = project(t, { programs: { tar: '' } })
  write('out/Deskpost_1.2.0_universal-unsigned.dmg', 'image')
  const { status, stdout } = run('macos-archive.mjs')
  assert.equal(status, 0)
  assert.match(stdout, /No update archive/)
  assert.deepEqual(calls(), [])
})

test('fails without any image, as nothing was bundled', (t) => {
  const { status, stderr } = project(t).run('macos-archive.mjs')
  assert.equal(status, 1)
  assert.match(stderr, /There is no out\/Deskpost_1\.2\.0_universal\.dmg.*macos-bundle\.mjs/)
})

test('names each entry that would break the update', () => {
  assert.deepEqual(entryProblems(GOOD.join('\n')), [])
  for (const entry of [
    '._Deskpost.app',
    'Deskpost.app/Contents/._Info.plist',
    './Deskpost.app/Contents/Info.plist',
    'Deskpost.app/./Contents',
    'Deskpost.app/../other',
    'Other.app/Contents/Info.plist',
    'Deskpost.application',
    '/Deskpost.app/Contents',
  ]) {
    const found = entryProblems([...GOOD, entry].join('\n'))
    assert.equal(found.length, 1, entry)
    assert.ok(found[0].includes(`"${entry}"`), entry)
  }
  assert.equal(entryProblems([...GOOD, '._Deskpost.app', '../x'].join('\n')).length, 2)
  assert.match(entryProblems('\n')[0], /empty/)
})

test('leaves no archive behind when an entry is wrong', (t) => {
  const { run, out } = packed(t, { entries: ['._Deskpost.app', ...GOOD, './x'] })
  const { status, stderr } = run('macos-archive.mjs')
  assert.equal(status, 1)
  assert.match(stderr, /"\._Deskpost\.app"/)
  assert.match(stderr, /"\.\/x"/)
  assert.deepEqual(out(), ['Deskpost_1.2.0_universal.dmg'])
})

test('leaves no archive behind when tar fails, to make it or to read it', (t) => {
  for (const [failing, message] of [
    ['*-czf*', /could not be made: disk full/],
    ['*-tzf*', /could not be read: disk full/],
  ]) {
    const { run, out } = packed(t, {
      tar: `case "$*" in *-czf*) echo part > ${ARCHIVE};; esac
        case "$*" in ${failing}) echo 'disk full' >&2; exit 1;; esac`,
    })
    const { status, stderr } = run('macos-archive.mjs')
    assert.equal(status, 1)
    assert.match(stderr, message)
    assert.deepEqual(out(), ['Deskpost_1.2.0_universal.dmg'])
  }
})

test(
  'sees the files that tar on a Mac leaves out of its list',
  { skip: process.platform !== 'darwin' && 'needs the tar of macOS' },
  async (t) => {
    const { folder, env, write, run } = project(t)
    const plist = write(
      'target/universal-apple-darwin/release/bundle/macos/Deskpost.app/Contents/Info.plist',
      'x',
    )
    write(IMAGE, 'image')
    const real = (command, ...args) => {
      const { status, stdout, stderr } = spawnSync(command, args, { env, encoding: 'utf8' })
      assert.equal(status, 0, stderr)
      return stdout
    }
    real('xattr', '-w', 'com.example.note', 'text', plist)
    const plain = join(folder, 'plain.tar.gz')
    real('tar', '-czf', plain, '-C', join(plist, '../../..'), 'Deskpost.app')
    assert.doesNotMatch(real('tar', '-tzf', plain), /\._/)
    assert.match(
      (await archiveProblems(plain)).join('\n'),
      /"Deskpost\.app\/Contents\/\._Info\.plist"/,
    )

    const made = run('macos-archive.mjs')
    assert.equal(made.stderr, '')
    assert.deepEqual(await archiveProblems(join(folder, ARCHIVE)), [])
  },
)
