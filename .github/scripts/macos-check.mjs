// Opens the finished Mac files again and checks them, before anything is
// uploaded. A signed file has to come from the team in APPLE_TEAM_ID.
// Run with: node .github/scripts/macos-check.mjs out/*
import {
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { basename, join } from 'node:path'
import { archiveProblems } from './macos-archive.mjs'
import {
  APP,
  HELPER,
  PROGRAMS,
  fileNames,
  main,
  releaseVersion,
  run,
  said,
  unlessBusy,
} from './macos-shared.mjs'

const IDENTIFIER = 'app.deskpost.desktop'
const ARCHITECTURES = ['arm64', 'x86_64']

const readIfThere = (path) => (existsSync(path) ? readFileSync(path, 'utf8') : '')

/** A run makes either the signed image with its archive, or one unsigned image. */
export function fileProblems(files, { image, unsigned, archive }) {
  const given = files.map((file) => basename(file))
  const wanted = given.includes(unsigned) ? [unsigned] : [image, archive]
  return [
    ...wanted.filter((name) => !given.includes(name)).map((name) => `${name} is missing.`),
    ...given
      .filter((name) => !wanted.includes(name))
      .map((name) => `${name} does not belong here. Expected: ${wanted.join(' and ')}.`),
  ]
}

/** Reads what `codesign -dvv` prints. A disk image has no hardened runtime. */
export function signatureProblems(output, team, isApp = true) {
  const field = (name) => new RegExp(`^${name}=(.*)$`, 'm').exec(output)?.[1]
  const found = []
  if (field('TeamIdentifier') !== team) {
    found.push(`Signed by team ${field('TeamIdentifier') ?? 'none'}, not ${team}.`)
  }
  if (isApp && !/^CodeDirectory .* flags=\w+\([^)]*\bruntime\b/m.test(output)) {
    found.push('No hardened runtime.')
  }
  // "Signed Time" stands there instead when the time comes from this computer.
  if (!field('Timestamp')) found.push('No secure timestamp.')
  return found
}

/** Reads what `lipo -archs` prints. */
export function architectureProblems(output) {
  const found = output.trim().split(/\s+/)
  if (found.toSorted().join() === ARCHITECTURES.join()) return []
  return [`Built for ${found.join(' and ') || 'nothing'}, not for ${ARCHITECTURES.join(' and ')}.`]
}

export function plistProblems(text, version) {
  const value = (key) =>
    new RegExp(`<key>${key}</key>\\s*<string>([^<]*)</string>`).exec(text)?.[1] ?? 'missing'
  const found = []
  for (const key of ['CFBundleShortVersionString', 'CFBundleVersion']) {
    if (value(key) !== version) found.push(`${key} has version ${value(key)}, not ${version}.`)
  }
  const identifier = value('CFBundleIdentifier')
  if (identifier !== IDENTIFIER) found.push(`The identifier is ${identifier}, not ${IDENTIFIER}.`)
  return found
}

/** The checks that an app and a disk image have in common. */
async function trustProblems(path, { verify = [], assess }) {
  const found = []
  const signature = await run('codesign', ['--verify', ...verify, path])
  if (signature.status !== 0) found.push(`The signature is not valid: ${said(signature)}`)
  const ticket = await run('xcrun', ['stapler', 'validate', path])
  if (ticket.status !== 0) found.push(`No valid ticket from Apple: ${said(ticket)}`)
  const gatekeeper = await run('spctl', [...assess, '-vv', path])
  // "accepted" alone is not enough: that is also the answer when Gatekeeper is off.
  const notarised = /^source=Notarized Developer ID$/m.test(gatekeeper.stderr + gatekeeper.stdout)
  if (gatekeeper.status !== 0 || !notarised) {
    found.push(`Gatekeeper does not take it as notarised: ${said(gatekeeper)}`)
  }
  return found
}

async function imageProblems(image, team) {
  const assess = ['-a', '-t', 'open', '--context', 'context:primary-signature']
  const { stderr } = await run('codesign', ['-dvv', image])
  return [...signatureProblems(stderr, team, false), ...(await trustProblems(image, { assess }))]
}

const IN_HELPER = `The helper ${HELPER}: `
const helperOf = (app) => join(app, 'Contents/MacOS', HELPER)
const executable = (path) => (statSync(path).mode & 0o111) === 0o111

/** The helper beside the program, which Tauri packs and signs with it. */
async function helperProblems(app) {
  const helper = helperOf(app)
  if (!existsSync(helper)) return [`The helper ${HELPER} is missing.`]
  const found = executable(helper) ? [] : [`The helper ${HELPER} is not executable.`]
  const lipo = await run('lipo', ['-archs', helper])
  found.push(...architectureProblems(lipo.stdout).map((problem) => IN_HELPER + problem))
  return found
}

/** Tauri packs every program of the package, so a new one would arrive here unseen. */
function strangerProblems(app) {
  const folder = join(app, 'Contents/MacOS')
  const strangers = existsSync(folder)
    ? readdirSync(folder).filter((name) => !PROGRAMS.includes(name))
    : []
  const expected = `Expected: ${PROGRAMS.join(' and ')}.`
  return strangers.toSorted().map((name) => `${name} does not belong beside the program. ${expected}`)
}

/** The checks that need no certificate. */
async function programProblems(app, version) {
  const program = join(app, 'Contents/MacOS/deskpost')
  const found = []
  if (!existsSync(program) || !executable(program)) {
    found.push('The program is not executable.')
  }
  const lipo = await run('lipo', ['-archs', program])
  found.push(...architectureProblems(lipo.stdout))
  found.push(...(await helperProblems(app)))
  found.push(...strangerProblems(app))
  found.push(...plistProblems(readIfThere(join(app, 'Contents/Info.plist')), version))
  return found
}

async function appProblems(where, app, { version, team, signed }) {
  if (!existsSync(app)) return [`${where}: There is no ${APP}.`]
  const found = (await programProblems(app, version)).map((problem) => `${where}: ${problem}`)
  if (!signed) return found

  // The signature of the app is that of its program. The helper has one of its own,
  // and a missing helper was named above.
  const signedCode = [[app, '']]
  if (existsSync(helperOf(app))) signedCode.push([helperOf(app), IN_HELPER])
  for (const architecture of ARCHITECTURES) {
    for (const [code, which] of signedCode) {
      const add = (problem) => found.push(`${where} (${architecture}): ${which}${problem}`)
      const signature = await run('codesign', ['-dvv', '--architecture', architecture, code])
      signatureProblems(signature.stderr, team).forEach(add)
      const read = ['-d', '--architecture', architecture, '--entitlements', '-', code]
      const entitlements = await run('codesign', read)
      // The path always goes to the error output, so only the other one counts.
      if (entitlements.status !== 0) add(`Entitlements could not be read: ${said(entitlements)}`)
      else if (entitlements.stdout.trim()) add(`It has entitlements: ${said(entitlements)}`)
    }
  }
  const checks = { verify: ['--deep', '--strict'], assess: ['--assess', '--type', 'execute'] }
  found.push(...(await trustProblems(app, checks)).map((problem) => `${where}: ${problem}`))
  return found
}

/** Unpacks like the updater: without the first part of each path, into a new folder. */
async function unpackProblems(archive, app) {
  const problems = await archiveProblems(archive)
  if (problems.length > 0) return problems
  mkdirSync(app, { recursive: true })
  const unpack = await run('tar', ['-xpzf', archive, '--strip-components', '1', '-C', app])
  return unpack.status === 0 ? [] : [`The update archive could not be unpacked: ${said(unpack)}`]
}

async function unmountProblems(mount) {
  // Apple's scanner may still be reading the files that were just checked.
  let detach = await run('hdiutil', ['detach', mount])
  if (detach.status !== 0) detach = await run('hdiutil', ['detach', '-force', mount])
  return detach.status === 0 ? [] : [`The disk image could not be unmounted: ${said(detach)}`]
}

async function check(files) {
  const version = releaseVersion(process.env, readFileSync('package.json', 'utf8'))
  const names = fileNames(version)
  const file = (name) => files.find((path) => basename(path) === name)
  const signed = !file(names.unsigned)
  const image = file(names.unsigned) ?? file(names.image)
  const archive = signed && file(names.archive)
  const team = process.env.APPLE_TEAM_ID ?? ''
  const about = { version, team, signed }

  const problems = fileProblems(files, names)
  if (signed && !/^[A-Z0-9]{10}$/.test(team)) {
    problems.push('Set APPLE_TEAM_ID to the Team ID of the certificate, ten letters and digits.')
  }
  const folder = mkdtempSync(join(tmpdir(), 'deskpost-'))
  const mount = join(folder, 'image')
  const apps = []
  let mounted = false
  try {
    if (image) {
      if (signed) {
        const found = await imageProblems(image, team)
        problems.push(...found.map((problem) => `The disk image: ${problem}`))
      }
      mkdirSync(mount)
      const options = ['-nobrowse', '-readonly', '-mountpoint', mount]
      const attach = await unlessBusy(() => run('hdiutil', ['attach', ...options, image]))
      mounted = attach.status === 0
      if (mounted) apps.push(['The app in the disk image', join(mount, APP)])
      else problems.push(`The disk image could not be opened: ${said(attach)}`)
    }
    if (archive) {
      const app = join(folder, 'archive', APP)
      const found = await unpackProblems(archive, app)
      problems.push(...found)
      if (found.length === 0) apps.push(['The app in the update archive', app])
    }
    for (const [where, app] of apps) problems.push(...(await appProblems(where, app, about)))
    const [one, other] = apps.map(([, app]) => app).filter((app) => existsSync(app))
    if (other) {
      const diff = await run('diff', ['-r', one, other])
      if (diff.status !== 0) problems.push(`The two apps are not the same: ${said(diff)}`)
    }
  } catch (error) {
    // What was found before it is still worth reading.
    problems.push(error.message)
  } finally {
    const left = mounted ? await unmountProblems(mount) : []
    problems.push(...left)
    if (left.length === 0) rmSync(folder, { recursive: true, force: true })
  }
  if (problems.length === 0) console.log(`${files.join(' and ')} passed every check.`)
  return problems
}

if (import.meta.main) await main(() => check(process.argv.slice(2)))
