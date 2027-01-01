// Run with: node --test .github/scripts/feed.test.mjs
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto'
import {
  copyFileSync,
  existsSync,
  readFileSync,
  readdirSync,
  renameSync,
  writeFileSync,
} from 'node:fs'
import { join } from 'node:path'
import { test } from 'node:test'
import { merge } from './feed.mjs'
import { project } from './testing/stand-ins.mjs'

const root = new URL('../../', import.meta.url)
const read = (path) => readFileSync(new URL(path, root), 'utf8')

// Tauri made the signature of this archive, with a key that was deleted afterwards.
// The Rust tests read the same files, so the app can read what this script writes.
const RECORDED = 'src-tauri/src/tests/updates'
const ARCHIVE = 'Deskpost_99.0.0_universal.app.tar.gz'
const SIGNATURE = `${ARCHIVE}.sig`
const DEB = 'Deskpost_99.0.0_amd64.deb'
const PROGRAM = 'Deskpost.app/Contents/MacOS/deskpost'
const KEY = read(`${RECORDED}/test-key.pub`).trim()
const ADDRESS = 'https://github.com/mrgodhani/deskpost/releases/latest/download/latest.json'

const tauriConfig = (updater) => ({
  productName: 'Deskpost',
  bundle: { macOS: { minimumSystemVersion: '13.3' } },
  plugins: { updater: { endpoints: [ADDRESS], pubkey: KEY, ...updater } },
})

/** What the job has before it writes the feed: the recorded archive and a package. */
function release(t, config = tauriConfig()) {
  const made = project(t)
  const file = (name) => join(made.folder, 'files', name)
  made.write('src-tauri/tauri.conf.json', JSON.stringify(config))
  made.write(`files/${DEB}`, 'made-up package')
  for (const name of [ARCHIVE, SIGNATURE]) {
    copyFileSync(new URL(`${RECORDED}/${name}`, root), file(name))
  }
  return {
    ...made,
    file,
    written: () => existsSync(file('latest.json')) && readFileSync(file('latest.json'), 'utf8'),
    feed: (...args) => made.run('feed.mjs', { args: ['v99.0.0', 'files', ...args] }),
  }
}

/** Runs the script. It has to name exactly these problems and leave no feed behind. */
function stops({ feed, written }, args, ...messages) {
  const { status, stderr } = feed(...args)
  assert.equal(status, 1, stderr)
  assert.equal(written(), false)
  const problems = stderr.trim().split('\n')
  assert.equal(problems.length, messages.length, stderr)
  messages.forEach((message, index) => assert.match(problems[index], message))
}

function passes({ feed, written }, args = []) {
  const { status, stderr } = feed(...args)
  assert.equal(stderr, '')
  assert.equal(status, 0)
  return JSON.parse(written())
}

/** Signs as Tauri does, with a key that lasts as long as the test. */
function signer() {
  const { publicKey, privateKey } = generateKeyPairSync('ed25519')
  const id = randomBytes(8)
  const raw = Buffer.from(publicKey.export({ format: 'jwk' }).x, 'base64url')
  const join = (...parts) => Buffer.concat(parts.map((part) => Buffer.from(part)))
  const text = (...lines) => Buffer.from(`${lines.join('\n')}\n`).toString('base64')
  return {
    id,
    pubkey: text('untrusted comment: public key', join('Ed', id, raw).toString('base64')),
    /** `shown`, `by` and `kind` are what it says about itself, if not the truth. */
    sign(
      data,
      {
        comment = 'timestamp:1\tfile:a\tversion:99.0.0',
        shown = comment,
        by = id,
        kind = 'ED',
      } = {},
    ) {
      const signature = sign(null, createHash('blake2b512').update(data).digest(), privateKey)
      return text(
        'untrusted comment: signature',
        join(kind, by, signature).toString('base64'),
        `trusted comment: ${shown}`,
        sign(null, join(signature, comment), privateKey).toString('base64'),
      )
    },
  }
}

/** Puts an app with this program in the place of the recorded one, and signs it. */
function pack({ write, folder, file }, program, { sign }) {
  write(`app/${PROGRAM}`, program)
  // In another file they are of no use to the app.
  write('app/Deskpost.app/Contents/Info.plist', `${KEY} ${ADDRESS}`)
  const made = spawnSync('tar', ['-czf', file(ARCHIVE), '-C', join(folder, 'app'), 'Deskpost.app'])
  assert.equal(made.status, 0)
  write(`files/${SIGNATURE}`, sign(readFileSync(file(ARCHIVE))))
}

test('makes the recorded feed from the archive and the signature that Tauri made', (t) => {
  const made = release(t)
  passes(made)
  assert.equal(made.written(), read(`${RECORDED}/latest.json`))
})

test('names the version, the oldest macOS and three files, and nothing else', () => {
  const from = 'https://github.com/mrgodhani/deskpost/releases/download/v99.0.0'
  const mac = { signature: read(`${RECORDED}/${SIGNATURE}`).trim(), url: `${from}/${ARCHIVE}` }
  assert.deepEqual(JSON.parse(read(`${RECORDED}/latest.json`)), {
    version: '99.0.0',
    minimum_macos: '13.3',
    platforms: {
      'darwin-aarch64': mac,
      'darwin-x86_64': mac,
      'linux-x86_64-deb': { signature: '', url: `${from}/${DEB}` },
    },
  })
})

test('the folder with the recorded update has only these four files, with a public key', () => {
  assert.deepEqual(readdirSync(new URL(RECORDED, root)).toSorted(), [
    ARCHIVE,
    SIGNATURE,
    'latest.json',
    'test-key.pub',
  ])
  assert.match(Buffer.from(KEY, 'base64').toString(), /^untrusted comment: minisign public key: /)
})

/** The key itself. The comment beside it can differ. */
const keyIn = (pubkey) => Buffer.from(pubkey, 'base64').toString().split(/\r?\n/)[1]

test('the app has a key of its own, and not the one of these tests', () => {
  const { pubkey } = JSON.parse(read('src-tauri/tauri.conf.json')).plugins.updater
  assert.match(keyIn(pubkey), /^RW[\w+/]{54}$/)
  assert.notEqual(keyIn(pubkey), keyIn(KEY))
})

test('stops for each missing file, and leaves no earlier feed behind', (t) => {
  for (const name of [DEB, ARCHIVE, SIGNATURE]) {
    const made = release(t)
    made.write('files/latest.json', 'from an earlier run')
    renameSync(made.file(name), join(made.folder, name))
    stops(made, [], new RegExp(`^${name.replaceAll('.', '\\.')} is missing\\.`))
  }
})

test('takes a signature only for this file, this version and the key in the app', (t) => {
  const mine = signer()
  const made = release(t, tauriConfig({ pubkey: mine.pubkey }))
  pack(made, `${mine.pubkey} ${ADDRESS}`, mine)
  // Without this, the refusals below could come from a signer that does it wrong.
  passes(made)

  const data = readFileSync(made.file(ARCHIVE))
  for (const [signature, message] of [
    ['', /\.sig is empty/],
    ['\n', /\.sig is empty/],
    ['not a signature', /\.sig is not a signature from Tauri/],
    [mine.pubkey, /\.sig is not a signature from Tauri/],
    // Not of a hash, as minisign once made them.
    [mine.sign(data, { kind: 'Ed' }), /\.sig is not a signature from Tauri/],
    [signer().sign(data), /\.sig is from another key/],
    [signer().sign(data, { by: mine.id }), /\.sig does not fit/],
    [mine.sign(Buffer.concat([data, Buffer.from('x')])), /\.sig does not fit/],
    [mine.sign(data, { shown: 'timestamp:1\tfile:a\tversion:99.0.1' }), /\.sig does not fit/],
    [mine.sign(data, { comment: 'version:98.0.0' }), /for version 98\.0\.0, not 99\.0\.0/],
    [mine.sign(data, { comment: 'timestamp:1\tfile:a' }), /for no version, not 99\.0\.0/],
    [mine.sign(data, { comment: 'file:version:99.0.0' }), /for no version, not 99\.0\.0/],
  ]) {
    made.write(`files/${SIGNATURE}`, signature)
    stops(made, [], message)
  }
})

/** The same text, with a change inside the Base64 that Tauri puts around it. */
const inside = (text, change) =>
  Buffer.from(change(Buffer.from(text, 'base64').toString())).toString('base64')
/** Faults that Node overlooks when it decodes, and the app does not. */
const FAULTS = {
  'a line break at the end': (text) => `${text}\n`,
  'a space in front': (text) => ` ${text}`,
  'wrapped lines': (text) => text.replace(/.{76}/g, '$&\n'),
  'a space in the second line': (text) => inside(text, (lines) => lines.replace('\n', '\n ')),
  'a space in the last line': (text) => inside(text, (lines) => lines.replace(/\n$/, ' \n')),
  'a comment that is not UTF-8': (text) =>
    Buffer.concat([Buffer.from([0xff]), Buffer.from(text, 'base64')]).toString('base64'),
}

test('refuses a key that the app could not read, even if the program has the same', async (t) => {
  const mine = signer()
  for (const [fault, change] of Object.entries(FAULTS)) {
    await t.test(fault, (t) => {
      const pubkey = change(mine.pubkey)
      const made = release(t, tauriConfig({ pubkey }))
      pack(made, `${pubkey} ${ADDRESS}`, mine)
      stops(made, [], /has no public key from Tauri/)
    })
  }
})

test('refuses a signature that the app could not read', async (t) => {
  const made = release(t)
  const signature = readFileSync(made.file(SIGNATURE), 'utf8').trim()
  // The script takes away what is around the signature, so the app never gets that.
  const { 'a line break at the end': end, 'a space in front': front, ...others } = FAULTS
  for (const [fault, change] of Object.entries(others)) {
    await t.test(fault, () => {
      made.write(`files/${SIGNATURE}`, change(signature))
      stops(made, [], /\.sig is not a signature from Tauri/)
    })
  }
  made.write(`files/${SIGNATURE}`, end(front(signature)))
  assert.equal(passes(made).platforms['darwin-aarch64'].signature, signature)
})

test('takes line ends of Windows inside a key and a signature, as the app does', (t) => {
  const windows = (text) => inside(text, (lines) => lines.replaceAll('\n', '\r\n'))
  const mine = signer()
  const pubkey = windows(mine.pubkey)
  const made = release(t, tauriConfig({ pubkey }))
  pack(made, `${pubkey} ${ADDRESS}`, { sign: (data) => windows(mine.sign(data)) })
  passes(made)
})

test('refuses the recorded archive once a single bit of it has changed', (t) => {
  const made = release(t)
  const changed = readFileSync(made.file(ARCHIVE))
  // This byte names the system that packed it. Unpacking it works as before.
  changed[9] ^= 1
  writeFileSync(made.file(ARCHIVE), changed)
  stops(made, [], /\.sig does not fit/)
})

test('looks for the key and the address in the program itself', (t) => {
  const mine = signer()
  const made = release(t, tauriConfig({ pubkey: mine.pubkey }))
  const bytes = (text) => Buffer.from(`\0\xfe${text}\xfe\0`, 'latin1')
  pack(made, bytes(ADDRESS), mine)
  stops(made, [], /does not contain the public key/)
  pack(made, bytes(mine.pubkey), mine)
  stops(made, [], /does not contain the feed address/)
  pack(made, bytes(mine.pubkey + ADDRESS), mine)
  passes(made)
})

test('stops when the archive has no program, or is none', (t) => {
  const mine = signer()
  const made = release(t, tauriConfig({ pubkey: mine.pubkey }))
  made.write(`files/${ARCHIVE}`, 'not an archive')
  made.write(`files/${SIGNATURE}`, mine.sign('not an archive'))
  stops(made, [], /^The program in .+\.tar\.gz could not be read: /)
})

test('without --config, only the address of this repository passes', (t) => {
  const endpoints = ['https://github.com/example/rehearsal/releases/latest/download/latest.json']
  for (const wrong of [endpoints, [ADDRESS, ...endpoints], [], undefined]) {
    const made = release(t, tauriConfig({ endpoints: wrong }))
    stops(made, [], /needs https:\/\/github\.com\/mrgodhani\/deskpost\/.* as its only entry/)
  }
})

test('stops for a configuration without a key or an oldest macOS', (t) => {
  for (const pubkey of [undefined, '', 'REPLACE ME']) {
    stops(release(t, tauriConfig({ pubkey })), [], /has no public key from Tauri/)
  }
  const { bundle, ...others } = tauriConfig()
  stops(release(t, others), [], /has no bundle\.macOS\.minimumSystemVersion/)
  stops(release(t, { bundle }), [], /as its only entry/, /has no public key from Tauri/)
})

test('a rehearsal has its own key and address, and needs no package', (t) => {
  const mine = signer()
  const from = 'https://github.com/example/rehearsal/releases'
  const address = `${from}/latest/download/latest.json`
  const updater = { endpoints: [address], pubkey: mine.pubkey }
  const made = release(t)
  made.write('rehearsal.json', JSON.stringify({ version: '99.0.0', plugins: { updater } }))
  pack(made, `${mine.pubkey} ${address}`, mine)
  renameSync(made.file(DEB), join(made.folder, DEB))

  const { platforms, ...others } = passes(made, ['--config', 'rehearsal.json'])
  assert.deepEqual(others, { version: '99.0.0', minimum_macos: '13.3' })
  assert.deepEqual(
    Object.values(platforms).map(({ url }) => url),
    [ARCHIVE, ARCHIVE, DEB].map((name) => `${from}/download/v99.0.0/${name}`),
  )
})

test('a rehearsal still needs an address on GitHub, as the files lie beside it', (t) => {
  const made = release(t)
  for (const address of [
    'https://example.com/latest.json',
    'http://github.com/example/rehearsal/releases/latest/download/latest.json',
    'https://github.com/example/rehearsal/releases/latest/download/latest.json?a=b',
  ]) {
    const updater = { endpoints: [address] }
    made.write('rehearsal.json', JSON.stringify({ plugins: { updater } }))
    stops(
      made,
      ['--config', 'rehearsal.json'],
      /needs the address of a feed on GitHub as its only entry/,
    )
  }
})

test('puts one configuration over the other as Tauri does', () => {
  const base = { a: { b: 1, c: [1, 2] }, d: 'text', e: 1 }
  const over = { a: { c: [3] }, d: { f: null, g: 2 }, e: null }
  assert.deepEqual(merge(base, over), { a: { b: 1, c: [3] }, d: { g: 2 } })
  assert.deepEqual(base, { a: { b: 1, c: [1, 2] }, d: 'text', e: 1 })
})

test('stops for arguments that it does not know', (t) => {
  const { run } = release(t)
  for (const args of [
    [],
    ['v99.0.0'],
    ['99.0.0', 'files'],
    ['v99', 'files'],
    ['v99.0.0', 'files', 'rehearsal.json'],
    ['v99.0.0', 'files', '--config'],
    ['v99.0.0', 'files', '--force'],
  ]) {
    const { status, stderr } = run('feed.mjs', { args })
    assert.equal(status, 1, args.join(' '))
    assert.notEqual(stderr, '')
  }
})

/** Every version of the Tauri CLI in a lock file, with what package.json asks for. */
const cliOf = (folder) => ({
  asked: JSON.parse(read(`${folder}package.json`)).devDependencies['@tauri-apps/cli'],
  locked: read(`${folder}pnpm-lock.yaml`)
    .match(/^ {2}'@tauri-apps\/cli(?:-[\w-]+)?@.+':\n {4}resolution: .+$/gm)
    .toSorted(),
})

test('the job that signs has the Tauri CLI of the project, and no other package', () => {
  const tools = cliOf('.github/update-tools/')
  assert.ok(tools.locked.length > 0)
  assert.deepEqual(tools, cliOf(''))
  const lock = read('.github/update-tools/pnpm-lock.yaml')
  assert.equal(lock.match(/^ {4}resolution: /gm).length, tools.locked.length)
})

test('Dependabot changes the Tauri CLI in both folders in one pull request', () => {
  const [, npm] = read('.github/dependabot.yml').split(/^ {2}- package-ecosystem: /m)
  assert.match(npm, /^npm\b/)
  assert.match(npm, /^ {4}directories:\n {6}- \/\n(?: {6}#.*\n)* {6}- \/\.github\/update-tools$/m)
  // A package goes into the first group that fits, so this one has to be the first.
  const [, groups] = npm.split(/^ {4}groups:\n/m)
  const [first] = groups.replace(/^ *#.*\n/gm, '').split(/^(?= {6}\S)/m)
  assert.equal(
    first,
    "      tauri-cli:\n        patterns: ['@tauri-apps/cli']\n        group-by: dependency-name\n",
  )
})
