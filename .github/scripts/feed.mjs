// Writes latest.json, from which the app learns about a new version. Before that it
// checks that the app will accept the signed archive.
// Run with: node .github/scripts/feed.mjs v1.2.0 files
// Only a rehearsal adds --config <file>, which gives it another key and feed address.
import { isUtf8 } from 'node:buffer'
import { spawnSync } from 'node:child_process'
import { createHash, createPublicKey, verify } from 'node:crypto'
import { existsSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { parseArgs } from 'node:util'
import { REPOSITORY } from './check-published.mjs'
import { APP, fileNames, main, said } from './macos-shared.mjs'
import { versionOf } from './release-notes.mjs'

const ADDRESS = `${REPOSITORY}/releases/latest/download/latest.json`
/** The files of a release lie beside its feed. */
const ON_GITHUB =
  /^(https:\/\/github\.com\/[\w.-]+\/[\w.-]+\/releases)\/latest\/download\/latest\.json$/
const PROGRAM = `${APP}/Contents/MacOS/deskpost`
const TRUSTED = 'trusted comment: '

const isObject = (value) => value !== null && typeof value === 'object' && !Array.isArray(value)

/** Puts `over` on top of `base` as Tauri does with --config (RFC 7396): null takes a value out. */
export function merge(base, over) {
  if (!isObject(over)) return over
  const merged = isObject(base) ? { ...base } : {}
  for (const [name, value] of Object.entries(over)) {
    if (value === null) delete merged[name]
    else merged[name] = merge(merged[name], value)
  }
  return merged
}

const NOTHING = Buffer.alloc(0)
/** Takes only exact Base64, as the app does. Node itself would skip spaces and line breaks. */
function decode(text = '') {
  const bytes = Buffer.from(text, 'base64')
  return bytes.toString('base64') === text ? bytes : NOTHING
}

/** Tauri packs the text files of minisign into Base64 once more. */
function lines(text) {
  const bytes = decode(text)
  return isUtf8(bytes) ? bytes.toString().split(/\r?\n/) : []
}

/** The ID and the key itself, or undefined if it is not a public key. */
function readKey(pubkey) {
  const key = decode(lines(pubkey)[1])
  if (key.length !== 42 || key.toString('latin1', 0, 2) !== 'Ed') return undefined
  const jwk = { kty: 'OKP', crv: 'Ed25519', x: key.toString('base64url', 10) }
  return { id: key.subarray(2, 10), key: createPublicKey({ key: jwk, format: 'jwk' }) }
}

/** What the plugin would refuse, or undefined. Checks the comment before it reads the version. */
function signatureProblem(archive, text, { id, key }, version) {
  if (!text) return 'is empty. The app would only offer the download page.'
  const [, first, comment = '', second] = lines(text)
  const [signed, whole] = [decode(first), decode(second)]
  // "ED" is a signature of the BLAKE2b hash, the only kind that Tauri makes.
  const known = signed.length === 74 && signed.toString('latin1', 0, 2) === 'ED'
  if (!known || whole.length !== 64 || !comment.startsWith(TRUSTED)) {
    return 'is not a signature from Tauri.'
  }
  if (!signed.subarray(2, 10).equals(id)) return 'is from another key than the one in the app.'

  const signature = signed.subarray(10)
  const about = comment.slice(TRUSTED.length)
  const hash = createHash('blake2b512').update(archive).digest()
  const genuine =
    verify(null, hash, key, signature) &&
    verify(null, Buffer.concat([signature, Buffer.from(about)]), key, whole)
  if (!genuine) return 'does not fit the archive and the key in the app.'

  const signedFor = about.split('\t').find((field) => field.startsWith('version:'))
  if (signedFor === `version:${version}`) return undefined
  return `is for ${signedFor?.replace(':', ' ') ?? 'no version'}, not ${version}.`
}

function programProblems(archive, wanted) {
  // The program is far larger than what Node takes by default.
  const read = spawnSync('tar', ['-xzOf', archive, PROGRAM], { maxBuffer: 2 ** 30 })
  if (read.status !== 0) {
    return [
      `could not be read: ${read.error?.message ?? said({ stdout: '', stderr: read.stderr })}`,
    ]
  }
  return Object.entries(wanted)
    .filter(([, text]) => !read.stdout.includes(text))
    .map(([name, text]) => `does not contain the ${name} ${text}. Was it built with it?`)
}

function configProblems({ endpoints, address, key, minimumMac }, file, rehearsal) {
  const found = []
  if (endpoints.length !== 1 || !(rehearsal ? ON_GITHUB.test(address) : address === ADDRESS)) {
    const wanted = rehearsal ? 'the address of a feed on GitHub' : ADDRESS
    found.push(`${file} needs ${wanted} as its only entry in plugins.updater.endpoints.`)
  }
  if (!key) {
    const hint = 'It may have no space or line break.'
    found.push(`${file} has no public key from Tauri in plugins.updater.pubkey. ${hint}`)
  }
  if (!minimumMac) found.push(`${file} has no bundle.macOS.minimumSystemVersion.`)
  return found
}

function feed(args) {
  const { values, positionals } = parseArgs({
    args,
    options: { config: { type: 'string' } },
    allowPositionals: true,
  })
  const [tag, folder, ...others] = positionals
  const version = versionOf(tag)
  if (!version || !folder || others.length > 0) {
    return ['Name a version tag and the folder with the files, such as: feed.mjs v1.2.0 files']
  }
  // A feed from an earlier run must not pass for one of this run.
  const feedFile = join(folder, 'latest.json')
  rmSync(feedFile, { force: true })

  const rehearsal = values.config !== undefined
  const readConfig = (path) => JSON.parse(readFileSync(path, 'utf8'))
  let config = readConfig('src-tauri/tauri.conf.json')
  if (rehearsal) config = merge(config, readConfig(values.config))
  const { endpoints = [], pubkey = '' } = config.plugins?.updater ?? {}
  const [address] = endpoints
  const key = readKey(pubkey)
  const minimumMac = config.bundle?.macOS?.minimumSystemVersion
  const settings = { endpoints, address, key, minimumMac }
  const problems = configProblems(settings, values.config ?? 'tauri.conf.json', rehearsal)

  const { archive } = fileNames(version)
  const signatureName = `${archive}.sig`
  const deb = `Deskpost_${version}_amd64.deb`
  const at = (name) => join(folder, name)
  // The app never downloads the package, so a rehearsal goes on without it.
  const needed = [archive, signatureName, ...(rehearsal ? [] : [deb])]
  const missing = needed.filter((name) => !existsSync(at(name)))
  problems.push(...missing.map((name) => `${name} is missing. Look at the step that makes it.`))
  if (problems.length > 0) return problems

  const signature = readFileSync(at(signatureName), 'utf8').trim()
  const refused = signatureProblem(readFileSync(at(archive)), signature, key, version)
  if (refused) problems.push(`${signatureName} ${refused}`)
  const wanted = { 'public key': pubkey, 'feed address': address }
  for (const problem of programProblems(at(archive), wanted)) {
    problems.push(`The program in ${archive} ${problem}`)
  }
  if (problems.length > 0) return problems

  const url = (name) => `${ON_GITHUB.exec(address)[1]}/download/v${version}/${name}`
  const mac = { signature, url: url(archive) }
  const platforms = {
    'darwin-aarch64': mac,
    'darwin-x86_64': mac,
    // Never installed by the app. Without this field, the plugin refuses the whole file.
    'linux-x86_64-deb': { signature: '', url: url(deb) },
  }
  const content = { version, minimum_macos: minimumMac, platforms }
  writeFileSync(feedFile, `${JSON.stringify(content, null, 2)}\n`)
  console.log(`Made ${feedFile}.`)
}

if (import.meta.main) await main(() => feed(process.argv.slice(2)))
