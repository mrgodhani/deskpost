// The parts of the interface: packages, helper code, the font and the styles.
import { existsSync, readdirSync, readFileSync, realpathSync } from 'node:fs'
import { join } from 'node:path'
import { readTexts } from './texts.mjs'

/** The folders of every installed version of a package, also of one that only another package uses. */
export function installed(root, name) {
  const store = join(root, 'node_modules/.pnpm')
  const folders = existsSync(store)
    ? readdirSync(store)
        .map((entry) => join(store, entry, 'node_modules', name))
        .filter((folder) => existsSync(join(folder, 'package.json')))
        .map((folder) => realpathSync(folder))
    : []
  return [...new Set(folders)].sort()
}

const firstComment = (source) => /\/\*+([\s\S]*?)\*+\//.exec(source)?.[1].trim() ?? ''

/** The reviewed parts, read from what is installed. Each version is an entry of its own. */
export function interfaceParts(root, reviewed) {
  const problems = []
  const items = Object.entries(reviewed).flatMap(([name, choice]) => {
    const found = installed(root, choice.inside ?? name)
    if (found.length === 0) problems.push(`${name} is not installed. Run pnpm install.`)
    return found.map((folder) => {
      const about = JSON.parse(readFileSync(join(folder, 'package.json'), 'utf8'))
      let { texts, lines } = readTexts(folder, { skip: choice.skip, only: choice.only })
      if (choice.comment) {
        const text = firstComment(readFileSync(join(folder, choice.comment), 'utf8'))
        texts = [{ path: choice.comment, text }]
        lines = []
      }
      if (choice.until) {
        texts = texts.map((t) => ({ ...t, text: t.text.split(choice.until)[0] }))
      }
      return {
        name,
        version: choice.inside ? `in ${choice.inside} ${about.version}` : about.version,
        licence: choice.licence ?? about.license,
        source: choice.source ?? `https://www.npmjs.com/package/${name}/v/${about.version}`,
        systems: ['macOS', 'Windows', 'Linux'],
        font: choice.font,
        texts,
        lines,
        authors: [],
      }
    })
  })
  return { items, problems }
}

/** Code that build tools add has no file. Its name says which tool it is from. */
const HELPERS = { vite: 'vite', rolldown: 'rolldown', 'plugin-vue': '@vitejs/plugin-vue' }

/** The package that a file or helper in the built interface is from, or null for our own. */
export function packageOf(id, reviewed = {}) {
  const path = id.replaceAll('\\', '/').replace(/[?#].*$/, '')
  if (path.startsWith('\0')) {
    const tool = /^\0\/?([^/:]+)/.exec(path)?.[1]
    return HELPERS[tool] ?? (tool ? `the helper "${path.slice(1)}"` : null)
  }
  const [, name, rest] = /.*(?:^|\/)node_modules\/((?:@[^/]+\/)?[^/]+)\/?(.*)$/.exec(path) ?? []
  if (!name) return null
  const inner = Object.entries(reviewed).find(([, c]) => c.inside === name && c.comment === rest)
  return inner?.[0] ?? name
}

/** The packages that our own styles bring in. */
export const styleImports = (css) =>
  [...css.matchAll(/@(?:import|plugin|config|reference)\s+(?:url\()?['"]([^'"]+)['"]/g)]
    .map(([, from]) => from)
    .filter((from) => !/^([./]|@\/|https?:)/.test(from))
    .map((from) => /^(?:@[^/]+\/)?[^/]+/.exec(from)[0])
