// Makes its own certificates with the openssl that the script uses, and throws them away.
import assert from 'node:assert/strict'
import { execFileSync, spawnSync } from 'node:child_process'
import { createHash, createHmac } from 'node:crypto'
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  readdirSync,
  rmSync,
  writeFileSync,
} from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { after, test } from 'node:test'
import { fileURLToPath } from 'node:url'
import { identities, problems, warnings } from './macos-certificate.mjs'

const script = fileURLToPath(new URL('macos-certificate.mjs', import.meta.url))
const folder = mkdtempSync(join(tmpdir(), 'macos-certificate-'))
after(() => rmSync(folder, { recursive: true }))

const team = 'ABCDE12345'
const name = `Developer ID Application: Zoé Example (${team})`
const password = 'correct horse'
const openssl = (...args) =>
  execFileSync('/usr/bin/openssl', args, { stdio: ['ignore', 'pipe', 'ignore'] })

/** A certificate with its key, as PEM text and as a .p12. */
function make({ cn = name, ou = team, days = 400, options = [] } = {}) {
  const [key, cert] = [join(folder, 'key.pem'), join(folder, 'cert.pem')]
  const request = ['req', '-x509', '-newkey', 'rsa:2048', '-nodes', '-utf8', '-sha256']
  openssl(
    ...request,
    '-days',
    `${days}`,
    '-subj',
    `/CN=${cn}/OU=${ou}`,
    '-keyout',
    key,
    '-out',
    cert,
  )
  const pem = readFileSync(cert, 'utf8') + readFileSync(key, 'utf8')
  const source = ['-inkey', key, '-in', cert, '-passout', `pass:${password}`]
  return { pem, p12: openssl('pkcs12', '-export', ...source, ...options) }
}

const good = make()
const second = make({ days: 398 })

/** One .p12 with everything from two. Openssl cannot make it, but Keychain Access can. */
function merge(...files) {
  const der = (tag, ...parts) => {
    const body = Buffer.concat(parts)
    const length = Buffer.alloc(4)
    length.writeUInt32BE(body.length)
    return Buffer.concat([Buffer.from([tag, 0x84]), length, body])
  }
  const children = (body) => {
    const found = []
    while (body.length > 0) {
      const extra = body[1] < 0x80 ? 0 : body[1] & 0x7f
      const length = extra ? body.readUIntBE(2, extra) : body[1]
      found.push(body.subarray(2 + extra, 2 + extra + length))
      body = body.subarray(2 + extra + length)
    }
    return found
  }
  const only = (body) => children(body)[0]
  const safes = files.map((file) => only(only(children(children(only(file))[1])[1])))
  const safe = der(0x30, ...safes)
  // The checksum of PKCS #12 with SHA-1 and one round (RFC 7292, appendix B).
  const salt = Buffer.alloc(8, 7)
  const wide = Buffer.from(`${password}\0`, 'utf16le').swap16()
  const key = createHash('sha1')
    .update(Buffer.alloc(64, 3))
    .update(Buffer.alloc(64, salt))
    .update(Buffer.alloc(64, wide))
    .digest()
  const mac = createHmac('sha1', key).update(safe).digest()
  const data = Buffer.from('06092a864886f70d010701', 'hex')
  const sha1 = Buffer.from('300906052b0e03021a0500', 'hex')
  return der(
    0x30,
    Buffer.from('020103', 'hex'),
    der(0x30, data, der(0xa0, der(0x04, safe))),
    der(0x30, der(0x30, sha1, der(0x04, mac)), der(0x04, salt)),
  )
}

// The script reads the Team ID beside it, so a copy gets the one of these certificates.
const copy = join(folder, 'repository/.github/scripts/macos-certificate.mjs')
mkdirSync(join(folder, 'repository/.github/scripts'), { recursive: true })
copyFileSync(script, copy)
writeFileSync(join(folder, 'repository/.github/apple-team-id'), `${team}\n`)

/** Starts the script as the workflow does. Nothing secret may be in what it prints. */
function run(p12, { file = copy, ...env } = {}) {
  const { status, stdout, stderr } = spawnSync(process.execPath, [file], {
    encoding: 'utf8',
    env: {
      ...process.env,
      CI: 'true',
      APPLE_CERTIFICATE: p12.toString('base64'),
      APPLE_CERTIFICATE_PASSWORD: password,
      APPLE_SIGNING_IDENTITY: name,
      ...env,
    },
  })
  const log = stdout + stderr
  assert.doesNotMatch(log, /PRIVATE KEY|correct horse/)
  assert.ok(!log.includes(p12.toString('base64').slice(0, 40)))
  return { status, log }
}

const expected = { identity: name, team, now: new Date() }
const day = 24 * 60 * 60 * 1000
/** The day that is so many days from now, as the script writes it. */
const date = (days) => new Date(Date.now() + days * day).toISOString().slice(0, 10)

test('accepts one certificate with its key, and says which one', () => {
  const { status, log } = run(good.p12)
  assert.equal(status, 0, log)
  assert.match(log, new RegExp(`^Ready to sign .*${date(400)} +[0-9A-F]{40} +Developer ID`))
  assert.doesNotMatch(log, /::/)
})

test('reads the newer kind of .p12 too', () => {
  const options = ['-keypbe', 'AES-256-CBC', '-certpbe', 'AES-256-CBC', '-macalg', 'sha256']
  assert.equal(run(make({ options }).p12).status, 0)
})

test('stops at two identities, and lists the fingerprint and end date of each', () => {
  const { status, log } = run(merge(good.p12, second.p12))
  assert.equal(status, 1)
  assert.match(log, /^::error::.*holds 2 certificates with their keys/)
  assert.match(log, new RegExp(`${date(400)} +[0-9A-F]{40} `))
  assert.match(log, new RegExp(`${date(398)} +[0-9A-F]{40} `))
})

test('stops at a certificate without its key, and lists it', () => {
  const key = join(folder, 'other.pem')
  writeFileSync(key, good.pem.replace(/-----BEGIN PRIVATE[^]+/, ''))
  const p12 = openssl('pkcs12', '-export', '-nokeys', '-in', key, '-passout', `pass:${password}`)
  const { status, log } = run(p12)
  assert.equal(status, 1)
  assert.match(log, /no certificate with its key/)
  assert.match(log, new RegExp(`${date(400)} +[0-9A-F]{40} `))
})

test('a key of another certificate does not make an identity', () => {
  const [certificate] = good.pem.split(/(?=-----BEGIN PRIVATE)/)
  const [, key] = second.pem.split(/(?=-----BEGIN PRIVATE)/)
  assert.equal(identities(certificate + key).length, 0)
  assert.equal(identities(good.pem + second.pem).length, 2)
})

test('names what is wrong with the certificate', () => {
  const found = (options, changes) => problems(make(options).pem, { ...expected, ...changes })
  const other = `Apple Development: Zoé Example (${team})`
  const kind = found({ cn: other }, { identity: other })
  assert.equal(kind.length, 1)
  assert.match(kind[0], /not a Developer ID Application certificate/)

  const identity = found({}, { identity: `Developer ID Application: Example (${team})` })
  assert.equal(identity.length, 1)
  assert.match(identity[0], /APPLE_SIGNING_IDENTITY/)

  const otherTeam = found({ ou: 'ZZZZZ99999' })
  assert.equal(otherTeam.length, 1)
  assert.match(otherTeam[0], /team ZZZZZ99999, not ABCDE12345/)

  const expired = found({}, { now: new Date(Date.now() + 401 * day) })
  assert.equal(expired.length, 1)
  assert.match(expired[0], new RegExp(`expired on ${date(400)}`))
})

test('the Team ID has to be filled in', () => {
  for (const missing of ['', 'REPLACE ME']) {
    const found = problems(good.pem, { ...expected, team: missing })
    assert.equal(found.length, 1)
    assert.match(found[0], /apple-team-id/)
  }
  const file = new URL('../apple-team-id', import.meta.url)
  assert.match(readFileSync(file, 'utf8'), /^(REPLACE ME|[A-Z0-9]{10})\n$/)
})

test('warns when less than 90 days are left', () => {
  const at = (left) => warnings(good.pem, new Date(Date.now() + (400 - left) * day))
  assert.deepEqual(at(90.1), [])
  assert.equal(at(89.9).length, 1)
  assert.match(at(89.9)[0], new RegExp(date(400)))

  const { status, log } = run(make({ days: 30 }).p12)
  assert.equal(status, 0)
  assert.match(log, new RegExp(`^::warning::.*${date(30)}`))
})

test('tells a wrong password from a file that is no .p12', () => {
  const wrong = run(good.p12, { file: script, APPLE_CERTIFICATE_PASSWORD: 'battery staple' })
  assert.equal(wrong.status, 1)
  assert.match(wrong.log, /^::error::APPLE_CERTIFICATE_PASSWORD does not open/)
  assert.doesNotMatch(wrong.log, /battery staple/)

  const broken = run(Buffer.from('not a certificate'), { file: script })
  assert.equal(broken.status, 1)
  assert.match(broken.log, /^::error::APPLE_CERTIFICATE is not a \.p12/)
})

test('names the variables that are not set', () => {
  const { status, log } = run(good.p12, { file: script, APPLE_SIGNING_IDENTITY: '' })
  assert.equal(status, 1)
  assert.match(log, /^::error::Set APPLE_SIGNING_IDENTITY\./)
})

test('the password and the key are in no argument and no file', () => {
  const calls = join(folder, 'calls')
  const temporary = join(folder, 'temporary')
  mkdirSync(temporary)
  // Notes how the script starts other programs.
  const spy = `import cp from 'node:child_process'
    import { appendFileSync } from 'node:fs'
    import { syncBuiltinESMExports } from 'node:module'
    const { spawnSync } = cp
    cp.spawnSync = (file, args, options) => {
      appendFileSync(process.env.CALLS, JSON.stringify([file, ...args]) + '\\n')
      return spawnSync(file, args, options)
    }
    syncBuiltinESMExports()`
  writeFileSync(join(folder, 'spy.mjs'), spy)
  const before = readdirSync(join(folder, 'repository'), { recursive: true })
  const env = { CALLS: calls, TMPDIR: temporary, NODE_OPTIONS: `--import=${folder}/spy.mjs` }
  assert.equal(run(good.p12, env).status, 0)
  assert.ok(existsSync(calls))
  assert.match(readFileSync(calls, 'utf8'), /^\["\/usr\/bin\/openssl"/)
  assert.doesNotMatch(readFileSync(calls, 'utf8'), /correct horse|PRIVATE KEY/)
  assert.deepEqual(readdirSync(temporary), [])
  assert.deepEqual(readdirSync(join(folder, 'repository'), { recursive: true }), before)
})
