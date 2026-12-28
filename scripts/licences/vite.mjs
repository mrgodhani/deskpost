// Puts the list of licences into the interface, and stops a build that has something nobody reviewed.
import { existsSync, readFileSync } from 'node:fs'
import { join } from 'node:path'
import { packageOf, styleImports } from './interface.mjs'
import { fingerprint, LIST, readChoices, ROOT } from './make.mjs'

const NAME = 'virtual:licences'
const ID = `\0${NAME}`

/** Tauri says when it builds, and also when that is for debugging. */
const isRelease = () => Boolean(process.env.TAURI_ENV_PLATFORM) && !process.env.TAURI_ENV_DEBUG

/** The list as it was made, if it was made from what is in use now. */
function currentList(root) {
  const path = join(root, LIST)
  if (!existsSync(path)) return { problem: 'There is no list of licences.' }
  const text = readFileSync(path, 'utf8')
  return JSON.parse(text).madeFrom === fingerprint(root)
    ? { text }
    : { problem: 'The list of licences is older than the packages or the reviewed choices.' }
}

export function licences({ root = ROOT } = {}) {
  return {
    name: 'licences',
    buildStart() {
      const { problem } = isRelease() ? currentList(root) : {}
      if (problem) this.error(`${problem} Run pnpm notices, and build again.`)
    },
    resolveId: (id) => (id === NAME ? ID : null),
    load(id) {
      if (id !== ID) return null
      // Without a list, the app says that it is a development build.
      const text = currentList(root).text ?? 'null'
      return `export default JSON.parse(${JSON.stringify(text)})`
    },
    generateBundle(_, bundle) {
      const reviewed = readChoices(root).interface
      const files = Object.values(bundle).flatMap((file) =>
        file.type === 'chunk' ? file.moduleIds : file.originalFileNames,
      )
      const styles = [...this.getModuleIds()].filter((id) => /\.css(\?|$)/.test(id))
      const used = [...files, ...styles]
        .filter((id) => id !== ID)
        .map((id) => packageOf(id, reviewed))
      for (const id of styles.filter((id) => !id.includes('node_modules'))) {
        const file = id.split('?')[0]
        if (existsSync(file)) used.push(...styleImports(readFileSync(file, 'utf8')))
      }
      const missing = [...new Set(used)].filter((name) => name && !Object.hasOwn(reviewed, name))
      if (missing.length > 0) {
        this.error(
          `The interface now contains ${missing.join(', ')}, which the list of licences does not ` +
            'have. Read its licence, and add it to "interface" in scripts/licences/choices.json.',
        )
      }
    },
  }
}
