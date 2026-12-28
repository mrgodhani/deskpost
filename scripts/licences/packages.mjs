// Asks Cargo which Rust packages end up in the app, and which only run while it is built.
import { execFileSync } from 'node:child_process'
import { fileURLToPath } from 'node:url'

export const TARGETS = {
  'aarch64-apple-darwin': 'macOS',
  'x86_64-apple-darwin': 'macOS',
  'x86_64-pc-windows-msvc': 'Windows',
  'x86_64-unknown-linux-gnu': 'Linux',
}
export const SYSTEMS = ['macOS', 'Windows', 'Linux']
const APP = 'sortwren'
// Rust picks its version by folder, too.
const cwd = fileURLToPath(new URL('../../', import.meta.url))

const cargo = (...args) =>
  execFileSync('cargo', args, {
    cwd,
    encoding: 'utf8',
    maxBuffer: 1 << 28,
    stdio: ['ignore', 'pipe', 'inherit'],
  })

/** Reads the output of `cargo tree --prefix none --format {p}`. */
export const readTree = (output) =>
  new Set([...output.matchAll(/^(\S+) v(\S+)/gm)].map(([, name, version]) => `${name} ${version}`))

/**
 * Packages needed only to build: build dependencies and macros of what ships,
 * with everything below them. It follows them for every system, because the
 * answer must not depend on the computer that asks.
 */
export function buildOnly(metadata, shipped) {
  const packages = new Map(metadata.packages.map((p) => [p.id, p]))
  const nodes = new Map(metadata.resolve.nodes.map((n) => [n.id, n]))
  const key = (id) => `${packages.get(id).name} ${packages.get(id).version}`
  const isMacro = (id) => packages.get(id).targets.some((t) => t.kind.includes('proc-macro'))
  const found = new Set()
  const follow = (id) => {
    if (found.has(id)) return
    found.add(id)
    for (const dep of nodes.get(id).deps) {
      if (dep.dep_kinds.some((k) => k.kind !== 'dev')) follow(dep.pkg)
    }
  }
  for (const id of nodes.keys()) {
    if (!shipped.has(key(id)) || isMacro(id)) continue
    for (const dep of nodes.get(id).deps) {
      const build = dep.dep_kinds.some((k) => k.kind === 'build')
      const normal = dep.dep_kinds.some((k) => k.kind === null)
      if (build || (normal && isMacro(dep.pkg))) follow(dep.pkg)
    }
  }
  return new Set([...found].map(key).filter((k) => !shipped.has(k)))
}

/** Every package of others in the app with its systems, and the ones that only build it. */
export function rustPackages() {
  const metadata = JSON.parse(cargo('metadata', '--locked', '--format-version', '1'))
  const systems = new Map()
  for (const [target, system] of Object.entries(TARGETS)) {
    const tree = cargo(
      ...['tree', '--locked', '--package', APP, '--target', target],
      ...['--edges', 'normal,no-proc-macro', '--prefix', 'none', '--format', '{p}'],
    )
    for (const key of readTree(tree)) systems.set(key, (systems.get(key) ?? new Set()).add(system))
  }
  const all = new Map(metadata.packages.map((p) => [`${p.name} ${p.version}`, p]))
  const missing = [...systems.keys()].filter((key) => !all.has(key))
  if (missing.length > 0) throw new Error(`Cargo gave no details of ${missing.join(', ')}.`)
  const shipped = [...systems]
    .map(([key, on]) => ({ ...all.get(key), systems: SYSTEMS.filter((s) => on.has(s)) }))
    .filter((p) => p.source)
  const building = [...buildOnly(metadata, new Set(systems.keys()))].map((key) => all.get(key))
  return { shipped, building }
}

/** The version of the Rust that builds, such as 1.100.1. */
export const rustVersion = () =>
  /^rustc (\S+)/.exec(execFileSync('rustc', ['--version'], { cwd, encoding: 'utf8' }))?.[1]
