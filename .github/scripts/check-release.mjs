// Stops a release that would ship with mismatched versions or a placeholder
// publisher. Run with: node .github/scripts/check-release.mjs v1.2.0
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'

export function problems({ tag, packageJson, cargoToml, tauriConfig }) {
  const found = []
  const version = /^v(\d+\.\d+\.\d+(?:-[0-9A-Za-z.-]+)?)$/.exec(tag ?? '')?.[1]
  if (!version) found.push(`The tag "${tag}" is not a version. Use a tag such as v1.2.0.`)

  const cargoVersion = /^\[workspace\.package\]\s*$[^[]*?^version\s*=\s*"([^"]+)"/m.exec(
    cargoToml,
  )?.[1]
  const versions = { 'package.json': JSON.parse(packageJson).version, 'Cargo.toml': cargoVersion }
  for (const [file, actual] of Object.entries(versions)) {
    if (version && actual !== version) {
      found.push(`${file} has version ${actual ?? 'missing'}, but the tag says ${version}.`)
    }
  }

  const { bundle, productName } = JSON.parse(tauriConfig)
  if (!bundle?.publisher || bundle.publisher.startsWith('REPLACE ME')) {
    found.push('Set bundle.publisher in src-tauri/tauri.conf.json to the legal publisher name.')
  } else if (bundle.publisher === productName) {
    found.push(
      'bundle.publisher must differ from productName. The Microsoft Store rejects a match.',
    )
  }
  return found
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const read = (path) => readFileSync(new URL(`../../${path}`, import.meta.url), 'utf8')
  const found = problems({
    tag: process.argv[2],
    packageJson: read('package.json'),
    cargoToml: read('Cargo.toml'),
    tauriConfig: read('src-tauri/tauri.conf.json'),
  })
  for (const problem of found) console.error(process.env.CI ? `::error::${problem}` : problem)
  if (found.length > 0) process.exit(1)
  console.log(`${process.argv[2]} is ready to build.`)
}
