// Stops a stable release that nobody would have to approve, or that is not on main.
// It catches a forgotten setting. GitHub itself enforces the approval.
// Run with: node .github/scripts/check-gate.mjs v1.2.0
import { spawnSync } from 'node:child_process'
import { readFileSync } from 'node:fs'
import { REPOSITORY } from './check-published.mjs'
import { hasFeed } from './check-release.mjs'
import { gh } from './draft-release.mjs'
import { versionOf } from './release-notes.mjs'

/** GitHub's answer about this repository, or null for "not found". */
function ask(path) {
  try {
    return JSON.parse(gh('api', `repos/{owner}/{repo}${path}`))
  } catch (error) {
    if (error.message.includes('HTTP 404')) return null
    throw error
  }
}

function repositoryProblems() {
  const repository = ask('')
  const found = []
  if (repository?.private !== false) {
    found.push(
      'The repository is private, so GitHub asks nobody for approval. Make it public first.',
    )
  }
  // The app looks for updates only at that address, and the notes lead there.
  const address = `https://github.com/${repository?.full_name}`
  if (repository && address !== REPOSITORY) {
    found.push(`The app expects its releases at ${REPOSITORY}, and this is ${address}.`)
  }
  return found
}

function environmentProblems(name, warnings) {
  const environment = ask(`/environments/${name}`)
  // GitHub would create it without protection as soon as a job names it.
  if (!environment) return [`The environment "${name}" does not exist. See docs/release.md.`]

  const found = []
  const rules = environment.protection_rules ?? []
  if (
    !rules.some(({ type, reviewers }) => type === 'required_reviewers' && reviewers?.length > 0)
  ) {
    found.push(`The environment "${name}" has no required reviewer. Add yourself.`)
  }
  // Not found here means that there is no limit at all.
  const allowed = ask(`/environments/${name}/deployment-branch-policies`)?.branch_policies ?? []
  if (allowed.length !== 1 || allowed[0].type !== 'tag' || allowed[0].name !== 'v*') {
    found.push(`The environment "${name}" must allow only tags named v*, and no branch.`)
  }
  if (environment.can_admins_bypass !== false) {
    warnings.push(`Administrators can skip the approval of "${name}". Turn that off.`)
  }
  return found
}

/** What is missing before a person has to approve each use of a secret. */
export function gate(workflow) {
  const warnings = []
  const environments = ['release', ...(hasFeed(workflow) ? ['update-key'] : [])]
  const checks = [
    repositoryProblems,
    ...environments.map((name) => () => environmentProblems(name, warnings)),
  ]
  const problems = checks.flatMap((check) => {
    try {
      return check()
    } catch (error) {
      return [`The approval gate could not be checked: ${error.message}`]
    }
  })
  return { problems, warnings }
}

function mainProblems(tag) {
  const range = [`refs/tags/${tag}^{commit}`, 'refs/remotes/origin/main']
  const options = { encoding: 'utf8' }
  const { status, stderr } = spawnSync('git', ['merge-base', '--is-ancestor', ...range], options)
  if (status === 0) return []
  if (status === 1) return [`${tag} is not on main. Merge first, then tag main with a new version.`]
  return [`Git cannot tell whether ${tag} is on main: ${stderr?.trim().split('\n')[0]}`]
}

if (import.meta.main) {
  const tag = process.argv[2]
  const version = versionOf(tag)
  const workflow = readFileSync(new URL('../workflows/release.yml', import.meta.url), 'utf8')
  const errors = []
  const warnings = []
  if (version) {
    const found = gate(workflow)
    warnings.push(...found.warnings)
    // A pre-release may come from a branch, and from before the gate is set up.
    if (version.includes('-')) warnings.push(...found.problems)
    else errors.push(...mainProblems(tag), ...found.problems)
  } else {
    errors.push(`The tag "${tag}" is not a version. Use a tag such as v1.2.0.`)
  }
  for (const text of errors) console.error(process.env.CI ? `::error::${text}` : text)
  for (const text of warnings) console.error(process.env.CI ? `::warning::${text}` : text)
  if (errors.length > 0) process.exit(1)
  console.log(`${tag} may be built.`)
}
