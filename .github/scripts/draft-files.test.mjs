// Run with: node --test .github/scripts/draft-files.test.mjs
import assert from 'node:assert/strict'
import { spawnSync } from 'node:child_process'
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { test } from 'node:test'
import { checksums, fileProblems, isUnsigned } from './draft-files.mjs'

const stable = [
  'Sortwren_1.2.0_universal.dmg',
  'Sortwren_1.2.0_universal.app.tar.gz',
  'Sortwren_1.2.0_amd64.deb',
  'Sortwren-licences.txt',
  'latest.json',
]
const image = 'Sortwren_1.2.0-rc.1_universal.dmg'
const unsignedImage = 'Sortwren_1.2.0-rc.1_universal-unsigned.dmg'
const archive = 'Sortwren_1.2.0-rc.1_universal.app.tar.gz'
const linux = ['Sortwren_1.2.0-rc.1_amd64.deb', 'Sortwren-licences.txt']

test('accepts exactly the files of a stable release', () => {
  assert.deepEqual(fileProblems('v1.2.0', stable), [])
})

test('names each missing file', () => {
  for (const file of stable) {
    const found = fileProblems(
      'v1.2.0',
      stable.filter((name) => name !== file),
    )
    assert.equal(found.length, 1, file)
    assert.ok(found[0].startsWith(`${file} is missing`), found[0])
  }
  assert.equal(fileProblems('v1.2.0', []).length, 5)
})

test('names each file too many, also one of another version', () => {
  const extra = ['Sortwren_1.1.0_amd64.deb', 'notes.md']
  const found = fileProblems('v1.2.0', [...stable, ...extra])
  assert.equal(found.length, 2)
  extra.forEach((file, index) => assert.ok(found[index].startsWith(`${file} does not belong`)))
})

test('never accepts an unsigned disk image for a stable release', () => {
  const unsigned = 'Sortwren_1.2.0_universal-unsigned.dmg'
  const [, ...others] = stable
  assert.equal(fileProblems('v1.2.0', [unsigned, ...others]).length, 2)
  assert.equal(fileProblems('v1.2.0', [unsigned, ...stable]).length, 1)
})

test('a pre-release may have an unsigned disk image, with or without the archive', () => {
  assert.deepEqual(fileProblems('v1.2.0-rc.1', [unsignedImage, ...linux]), [])
  assert.deepEqual(fileProblems('v1.2.0-rc.1', [unsignedImage, archive, ...linux]), [])
  assert.match(fileProblems('v1.2.0-rc.1', [image, unsignedImage, archive, ...linux])[0], /belong/)
  assert.equal(isUnsigned([unsignedImage, ...linux]), true)
})

test('a signed pre-release needs the archive, and none has an update feed', () => {
  assert.deepEqual(fileProblems('v1.2.0-rc.1', [image, archive, ...linux]), [])
  assert.match(fileProblems('v1.2.0-rc.1', [image, ...linux])[0], /app\.tar\.gz is missing/)
  const withFeed = [image, archive, ...linux, 'latest.json']
  assert.match(fileProblems('v1.2.0-rc.1', withFeed)[0], /^latest\.json does not belong/)
  assert.equal(isUnsigned([image, archive, ...linux]), false)
})

test('shasum accepts the checksums, and notices a changed file', (t) => {
  const folder = mkdtempSync(join(tmpdir(), 'draft-files-'))
  t.after(() => rmSync(folder, { recursive: true }))
  for (const name of stable) writeFileSync(join(folder, name), `made-up ${name}`)
  const digests = checksums(folder, stable)
  writeFileSync(join(folder, 'SHA256SUMS'), digests)

  const check = () => {
    const options = { cwd: folder, encoding: 'utf8' }
    return spawnSync('shasum', ['-a', '256', '-c', 'SHA256SUMS'], options)
  }
  assert.equal(check().status, 0)
  assert.equal(check().stdout.match(/: OK$/gm).length, stable.length)
  writeFileSync(join(folder, stable[0]), 'something else')
  assert.notEqual(check().status, 0)
  assert.match(check().stdout, /universal\.dmg: FAILED/)
})
