// Packs the compiled programs into the app and the disk image. With the Apple
// credentials, Tauri notarises the app and this script the image. Without them,
// the image is named "-unsigned". Run with: node .github/scripts/macos-bundle.mjs
// Only a rehearsal adds --config <file>, which Tauri puts over tauri.conf.json.
import {
  chmodSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  renameSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { parseArgs } from 'node:util'
import {
  LATER,
  PROGRAMS,
  RELEASE,
  fileNames,
  main,
  releaseVersion,
  run,
  said,
  unlessBusy,
} from './macos-shared.mjs'

const TAURI_MINUTES = 120
const CERTIFICATE = ['APPLE_CERTIFICATE', 'APPLE_CERTIFICATE_PASSWORD']
const NOTARY = ['APPLE_SIGNING_IDENTITY', 'APPLE_API_ISSUER', 'APPLE_API_KEY']
const KEY_FILE = ['APPLE_API_KEY_BASE64', 'APPLE_API_KEY_PATH']

/**
 * GitHub passes a missing secret as empty text, which Tauri would try to import.
 * The other two make Tauri log the command with the certificate's password.
 */
export function tauriEnvironment(env) {
  const unwanted = ([name, value]) =>
    (name.startsWith('APPLE_') && value === '') || /^(TAURI_CLI_VERBOSITY|RUST_LOG)$/.test(name)
  return Object.fromEntries(Object.entries(env).filter((entry) => !unwanted(entry)))
}

export function credentialProblems(env) {
  // Without a certificate, codesign takes the identity from the keychain of this Mac.
  const needed = CERTIFICATE.some((name) => env[name]) ? [...CERTIFICATE, ...NOTARY] : [...NOTARY]
  const missing = needed.filter((name) => !env[name])
  if (!KEY_FILE.some((name) => env[name])) missing.push(KEY_FILE.join(' or '))
  if (missing.length === 0) return []
  return [`Missing: ${missing.join(', ')}. Set them, or none of the Apple variables.`]
}

/** Reads what `notarytool submit --output-format json` prints. */
export function submission(output) {
  try {
    const { id, status } = JSON.parse(output)
    return { id, status }
  } catch {
    return { id: undefined, status: undefined }
  }
}

function writeKey(folder, base64) {
  const key = Buffer.from(base64, 'base64').toString()
  if (!key.includes('PRIVATE KEY')) {
    throw new Error('APPLE_API_KEY_BASE64 is not a .p8 file in base64. See docs/release.md.')
  }
  const path = join(folder, 'notary-key.p8')
  writeFileSync(path, key, { mode: 0o600 })
  return path
}

async function notarise(image, env) {
  const key = ['--key', env.APPLE_API_KEY_PATH, '--key-id', env.APPLE_API_KEY]
  key.push('--issuer', env.APPLE_API_ISSUER)
  const wait = ['--wait', '--timeout', '60m', '--output-format', 'json']
  const answer = await run('xcrun', ['notarytool', 'submit', image, ...key, ...wait], { env })
  const { id, status } = submission(answer.stdout)
  const result = `status ${status ?? 'unknown'}, submission ${id ?? 'unknown'}`
  // The exit code says less: it can be 0 for an image that Apple rejected.
  if (status === 'Accepted') return

  if (id) {
    const log = await run('xcrun', ['notarytool', 'log', id, ...key], { env })
    if (log.status === 0) console.log(`Apple’s log:\n${log.stdout}`)
    else console.log(`Apple’s log could not be fetched: ${said(log)}`)
  } else {
    console.log(`There is no log, because Apple gave no submission ID: ${said(answer)}`)
  }
  const advice = status === 'Invalid' ? 'Fix what Apple’s log names.' : LATER
  throw new Error(`Apple did not accept the disk image: ${result}. ${advice}`)
}

export async function bundle(given = process.env, options = []) {
  // Throws for anything else, so that no option gets lost without a word.
  const { config } = parseArgs({ args: options, options: { config: { type: 'string' } } }).values
  const own = config === undefined ? {} : JSON.parse(readFileSync(config, 'utf8'))
  const env = tauriEnvironment(given)
  // Tauri names the files after the version in this file, if it has one.
  const version = own.version ?? releaseVersion(env, readFileSync('package.json', 'utf8'))
  const names = fileNames(version)
  const signed = [...CERTIFICATE, ...NOTARY, ...KEY_FILE].some((name) => env[name])
  if (signed) {
    const problems = credentialProblems(env)
    if (problems.length > 0) return problems
  } else {
    env.APPLE_SIGNING_IDENTITY = '-'
  }

  const programs = PROGRAMS.map((name) => `${RELEASE}/${name}`)
  const missing = programs.filter((program) => !existsSync(program))
  if (missing.length > 0) {
    const advice = 'Compile it first, see "Build by hand" in docs/release.md.'
    return missing.map((program) => `There is no ${program}. ${advice}`)
  }
  // GitHub's artifacts lose this permission, and Tauri packs an app that cannot start.
  for (const program of programs) chmodSync(program, 0o755)
  // A file from an earlier run must not pass for one of this run.
  for (const name of Object.values(names)) rmSync(join('out', name), { force: true })

  const keyFolder = mkdtempSync(join(tmpdir(), 'sortwren-'))
  const image = `${RELEASE}/bundle/dmg/${names.image}`
  try {
    if (signed) env.APPLE_API_KEY_PATH ??= writeKey(keyFolder, env.APPLE_API_KEY_BASE64)
    delete env.APPLE_API_KEY_BASE64
    // Never with --verbose, which logs the certificate's password.
    const args = ['bundle', '--target', 'universal-apple-darwin', '--bundles', 'app,dmg']
    if (config !== undefined) args.push('--config', config)
    // Trying again also signs and notarises the app again. The time is for all of it.
    const start = performance.now()
    const tauri = await unlessBusy(() => {
      const spent = Math.floor((performance.now() - start) / 60_000)
      const minutes = Math.max(TAURI_MINUTES - spent, 1)
      return run('node_modules/.bin/tauri', args, { env, show: true, minutes })
    })
    if (tauri.status !== 0) return [`Tauri failed with ${tauri.status}. Its messages are above.`]
    if (!existsSync(image)) return [`Tauri made no ${names.image}. Is this the right version?`]
    if (signed) {
      await notarise(image, env)
      const staple = await run('xcrun', ['stapler', 'staple', image], { env })
      if (staple.status !== 0) return [`The disk image could not be stapled: ${said(staple)}`]
    }
  } finally {
    rmSync(keyFolder, { recursive: true, force: true })
  }

  // Only now, so that "out" never has an image that Apple has not accepted.
  const file = join('out', signed ? names.image : names.unsigned)
  mkdirSync('out', { recursive: true })
  renameSync(image, file)
  console.log(`Made ${file}.`)
}

if (import.meta.main) await main(() => bundle(process.env, process.argv.slice(2)))
