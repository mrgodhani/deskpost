// Starts the release after its pull request is merged: makes the version tag on that commit and
// runs release.yml for it. Any other push does nothing. CI calls it after every check has passed.
// Run with: node .github/scripts/tag-release.mjs <the commit that main was at before the push>
import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { gate } from './check-gate.mjs'
import { gh } from './draft-release.mjs'
import { clean, isStable } from './version.mjs'

const at = (path) => fileURLToPath(new URL(`../../${path}`, import.meta.url))

function git(...args) {
  const { status, error, stdout, stderr } = spawnSync('git', args, {
    cwd: at('.'),
    encoding: 'utf8',
  })
  if (status !== 0) throw new Error(`git ${args[0]} failed: ${clean(error?.message ?? stderr)}`)
  return stdout.trim()
}

/** The commit of a tag on GitHub, or undefined. Our version tags are never annotated. */
function commitOf(tag) {
  // Unlike asking for one tag, this answers with a list and not with an error when there is none.
  const found = JSON.parse(gh('api', `repos/{owner}/{repo}/git/matching-refs/tags/${tag}`))
  return found.find(({ ref }) => ref === `refs/tags/${tag}`)?.object.sha
}

/** Says what it did. Throws before the tag is made if the release could not be built. */
function start(before) {
  const { version } = JSON.parse(readFileSync(at('package.json'), 'utf8'))
  if (version === JSON.parse(git('show', `${before}:package.json`)).version) {
    return 'This push has no new version, so there is nothing to release.'
  }
  if (!isStable(version)) return `${version} is a pre-release. Tag it by hand on its branch.`

  const tag = `v${version}`
  const head = git('rev-parse', 'HEAD')
  const tagged = commitOf(tag)
  if (tagged && tagged !== head) throw new Error(`${tag} is already the tag of another commit.`)

  // A tag can never be used again, so everything that would stop the release is asked first.
  const check = spawnSync(process.execPath, [at('.github/scripts/check-release.mjs'), tag], {
    stdio: 'inherit',
  })
  const { problems } = gate(readFileSync(at('.github/workflows/release.yml'), 'utf8'))
  if (check.status !== 0) problems.unshift(`${tag} is not ready. Nothing was tagged.`)
  if (problems.length > 0) throw new Error(problems.join('\n'))

  // After a failure between the two steps, running the job again goes on here.
  if (!tagged) {
    try {
      gh('api', 'repos/{owner}/{repo}/git/refs', '-f', `ref=refs/tags/${tag}`, '-f', `sha=${head}`)
    } catch (error) {
      // GitHub can refuse this for good when a later push changed a workflow.
      throw new Error(
        `${error.message}\nIf it fails again, tag this commit by hand, which also starts the release: ` +
          `git fetch origin && git tag ${tag} ${head} && git push origin ${tag}`,
      )
    }
  }
  // GitHub starts nothing by itself for a tag that a workflow made.
  gh('workflow', 'run', 'release.yml', '--ref', tag)
  return `${tag} is tagged, and its release has started. Approve it under Actions.`
}

try {
  console.log(start(process.argv[2]))
} catch (error) {
  for (const line of error.message.split('\n')) {
    console.error(process.env.CI ? `::error::${line}` : line)
  }
  process.exitCode = 1
}
