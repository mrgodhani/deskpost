// Checks what a visitor who is not signed in gets after a release was published.
// Run with: pnpm release:published v1.2.0
import { setTimeout as wait } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { clean, isStable, parse } from './version.mjs'

const REPOSITORY = 'https://github.com/mrgodhani/sortwren'

/** Asks as anybody can. A download is stopped as soon as it begins. */
async function ask(url, read = (response) => response.body?.cancel()) {
  try {
    const response = await fetch(url, { signal: AbortSignal.timeout(20_000) })
    const { status, ok } = response
    return { status, ok, url: response.url, body: await read(response) }
  } catch (error) {
    return { failed: `${clean(url)} does not answer: ${error.cause?.message || error.message}` }
  }
}

const refusal = ({ failed, ok, status }, url) =>
  failed ?? (ok ? undefined : `${clean(url)} answers ${status}.`)

/** Where the address of the latest release leads. */
async function checkLatest(tag, address) {
  const latest = `${address}/releases/latest`
  const answer = await ask(latest)
  const leads = answer.url?.endsWith(`/releases/tag/${tag}`)
  if (isStable(tag.slice(1))) {
    const refused = refusal(answer, latest)
    if (refused) return [refused]
    return leads ? [] : [`${latest} leads to ${answer.url}, not to ${tag}.`]
  }
  if (leads) return [`${latest} leads to the pre-release ${tag}. Everybody would get it.`]
  // Without a stable release there is nothing to lead to.
  return answer.status === 404 ? [] : [refusal(answer, latest)].filter(Boolean)
}

/** What the app reads to find an update, and every file it could download then. */
async function checkFeed(tag, address) {
  const url = `${address}/releases/latest/download/latest.json`
  const answer = await ask(url, (response) => response.text())
  const refused = refusal(answer, url)
  if (refused) return [refused]
  let feed
  try {
    feed = JSON.parse(answer.body)
  } catch {
    return [`${url} is not JSON.`]
  }

  const found = []
  if (feed?.version !== tag.slice(1)) {
    found.push(`${url} has the version ${JSON.stringify(feed?.version)}, not ${tag.slice(1)}.`)
  }
  const platforms = Object.values(feed?.platforms ?? {})
  const files = [...new Set(platforms.map((platform) => String(platform?.url)))]
  if (files.length === 0) found.push(`${url} has no address to download from.`)
  const refusals = await Promise.all(files.map(async (file) => refusal(await ask(file), file)))
  return [...found, ...refusals.filter(Boolean)]
}

/** Asks until all is right or the time is over. Returns the problems of the last try. */
export async function checkPublished(tag, options = {}) {
  const { address = REPOSITORY, time = 120_000, pause = 10_000 } = options
  const end = Date.now() + time
  for (;;) {
    const found = await checkLatest(tag, address)
    if (isStable(tag.slice(1))) found.push(...(await checkFeed(tag, address)))
    if (found.length === 0 || Date.now() + pause > end) return found
    await wait(pause)
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const tag = process.argv[2] ?? ''
  if (!tag.startsWith('v') || !parse(tag.slice(1))) {
    console.error(`"${clean(tag)}" is not a version tag. Use one such as v1.2.0.`)
    process.exit(1)
  }
  console.log(`Asking GitHub about ${tag}. This can take two minutes.`)
  const found = await checkPublished(tag)
  for (const problem of found) console.error(problem)
  if (found.length > 0) {
    console.error('Stop here, and see "Rollback" in docs/release.md.')
    process.exit(1)
  }
  console.log(isStable(tag.slice(1)) ? `Everybody can get ${tag}.` : `${tag} is not the latest.`)
}
