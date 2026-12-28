// Checks the Mac signing certificate before anything is signed with it. Reads
// APPLE_CERTIFICATE (a .p12 in base64), APPLE_CERTIFICATE_PASSWORD and
// APPLE_SIGNING_IDENTITY. Run with: node .github/scripts/macos-certificate.mjs
import { spawnSync } from 'node:child_process'
import { X509Certificate, createPrivateKey } from 'node:crypto'
import { readFileSync } from 'node:fs'

const DAY = 24 * 60 * 60 * 1000
const KIND = 'Developer ID Application: '

const blocks = (pem, label) =>
  pem.match(new RegExp(`-----BEGIN ${label}-----[^-]+-----END ${label}-----`, 'g')) ?? []
const certificates = (pem) => blocks(pem, 'CERTIFICATE').map((block) => new X509Certificate(block))
const subject = (certificate) => certificate.toLegacyObject().subject
const endDate = (certificate) => certificate.validToDate.toISOString().slice(0, 10)
/** The fingerprint is written as `security find-identity` does. */
const line = (certificate) =>
  `${endDate(certificate)}  ${certificate.fingerprint.replaceAll(':', '')}  ${subject(certificate).CN}`

/** The certificates whose key is there as well. Only they can sign. */
export function identities(pem) {
  const keys = blocks(pem, 'PRIVATE KEY').map((block) => createPrivateKey(block))
  return certificates(pem).filter((found) => keys.some((key) => found.checkPrivateKey(key)))
}

/** Takes what openssl reads from the .p12. An empty list means that nothing is wrong. */
export function problems(pem, { identity, team, now }) {
  const usable = identities(pem)
  if (usable.length !== 1) {
    const count =
      usable.length === 0
        ? 'no certificate with its key'
        : `${usable.length} certificates with their keys`
    const listed = (usable.length === 0 ? certificates(pem) : usable).map(line)
    return [
      `The .p12 holds ${count}, but it needs exactly one. Export one entry from "My Certificates" in Keychain Access.`,
      ...listed.map((text) => `In the .p12: ${text}`),
    ]
  }

  const [certificate] = usable
  const { CN: name, OU: owner } = subject(certificate)
  const found = []
  if (!name?.startsWith(KIND)) {
    found.push(`"${name}" is not a Developer ID Application certificate. Export that one.`)
  }
  if (name !== identity) {
    found.push(`APPLE_SIGNING_IDENTITY is not the name of the certificate, "${name}". Correct it.`)
  }
  if (!/^[A-Z0-9]{10}$/.test(team)) {
    found.push('Put your Team ID, 10 letters and digits, into .github/apple-team-id.')
  } else if (owner !== team) {
    found.push(
      `The certificate belongs to team ${owner}, not ${team}. Export the right one, or correct .github/apple-team-id.`,
    )
  }
  if (certificate.validToDate <= now) {
    found.push(`The certificate expired on ${endDate(certificate)}. Create a new one.`)
  }
  return found
}

/** Released apps keep working after the end date, but a new version cannot be signed. */
export function warnings(pem, now) {
  return identities(pem)
    .filter((certificate) => certificate.validToDate - now < 90 * DAY)
    .map(
      (certificate) => `The certificate expires on ${endDate(certificate)}. Create a new one soon.`,
    )
}

/** The certificates and keys as text, which stays in memory. */
function open(p12) {
  // Apple's openssl reads the older kind of .p12 too. OpenSSL 3 and Node refuse it.
  const { status, stdout, stderr, error } = spawnSync(
    '/usr/bin/openssl',
    ['pkcs12', '-nodes', '-passin', 'env:APPLE_CERTIFICATE_PASSWORD'],
    { input: Buffer.from(p12, 'base64'), encoding: 'utf8' },
  )
  if (error) return { problem: `/usr/bin/openssl did not start: ${error.code}.` }
  if (status === 0) return { pem: stdout }
  if (/invalid password/.test(stderr)) {
    return { problem: 'APPLE_CERTIFICATE_PASSWORD does not open the .p12. Set the right one.' }
  }
  return {
    problem:
      'APPLE_CERTIFICATE is not a .p12 in base64. Make it with: openssl base64 -A -in cert.p12',
  }
}

function stop(found) {
  for (const problem of found) console.error(process.env.CI ? `::error::${problem}` : problem)
  process.exit(1)
}

if (import.meta.main) {
  const { env } = process
  const missing = [
    'APPLE_CERTIFICATE',
    'APPLE_CERTIFICATE_PASSWORD',
    'APPLE_SIGNING_IDENTITY',
  ].filter((name) => !env[name])
  if (missing.length > 0) stop([`Set ${missing.join(', ')}. See docs/release.md.`])

  const { pem, problem } = open(env.APPLE_CERTIFICATE)
  if (problem) stop([problem])
  const team = readFileSync(new URL('../apple-team-id', import.meta.url), 'utf8').trim()
  const now = new Date()
  const found = problems(pem, { identity: env.APPLE_SIGNING_IDENTITY, team, now })
  if (found.length > 0) stop(found)
  for (const warning of warnings(pem, now)) {
    console.log(env.CI ? `::warning::${warning}` : warning)
  }
  console.log(`Ready to sign until ${line(identities(pem)[0])}`)
}
