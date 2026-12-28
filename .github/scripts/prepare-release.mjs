// Prepares a release: raises the version in every file and drafts its notes in CHANGELOG.md.
// It never commits, tags or pushes. Run with: pnpm release:prepare [version] [--rc] [--since tag]
import { spawnSync } from 'node:child_process'
import { existsSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { join } from 'node:path'
import { parseArgs } from 'node:util'
import { sectionsOf } from './release-notes.mjs'
import {
  clean,
  isStable,
  nextVersion,
  readCommit,
  versionsOf,
  withoutControls,
} from './version.mjs'

const FILES = ['CHANGELOG.md', 'Cargo.lock', 'Cargo.toml', 'package.json']

// A commit goes under the first heading that fits.
const HEADINGS = [
  ['Changes you need to act on', ({ breaking }) => breaking],
  ['New', ({ type }) => type === 'feat'],
  ['Fixed', ({ type }) => type === 'fix'],
  ['Faster', ({ type }) => type === 'perf'],
]
const headingOf = (commit) => HEADINGS.find(([, fits]) => fits(commit))?.[0]

/** Runs a program without a shell, so that nothing in an argument is interpreted. */
function run(command, args, cwd) {
  const { status, signal, error, stdout, stderr } = spawnSync(command, args, {
    cwd,
    encoding: 'utf8',
    maxBuffer: Infinity,
    stdio: ['inherit', 'pipe', 'pipe'],
  })
  if (status === 0) return stdout
  const reason = error?.message ?? (signal ? `It was stopped by ${signal}.` : stderr)
  throw new Error(`This command failed: ${command} ${args.join(' ')}\n${reason}`)
}

function readArguments() {
  const { values, positionals } = parseArgs({
    allowPositionals: true,
    options: { rc: { type: 'boolean' }, since: { type: 'string' } },
  })
  if (positionals.length > 1) throw new Error('Name one version only.')
  return { named: positionals[0], ...values }
}

/** Replaces the version in the text of a file, and leaves the rest as it is. */
function setVersion(path, text, pattern, version) {
  if (!pattern.test(text)) throw new Error(`${path} has no version to change.`)
  return text.replace(pattern, (_, before, after) => before + version + after)
}

/** The text below the heading of a version, or undefined without such a heading. */
const sectionOf = (changelog, version) => sectionsOf(changelog, version)[0]?.below.join('\n').trim()

/** Puts a section on top, below the title. */
function addSection(changelog, version, notes) {
  const first = changelog.search(/^##\s/m)
  const title = first < 0 ? changelog : changelog.slice(0, first)
  const older = first < 0 ? '' : changelog.slice(first)
  const parts = [title.trimEnd(), `## ${version}`, notes, older.trimEnd()]
  return parts.filter(Boolean).join('\n\n') + '\n'
}

function draftNotes(commits) {
  return HEADINGS.map(([heading]) => {
    const entries = commits
      .filter((commit) => headingOf(commit) === heading)
      .map(({ text, hash }) => `- [draft] ${text} (${hash})`)
    return entries.length > 0 ? `### ${heading}\n\n${entries.join('\n')}` : ''
  })
    .filter(Boolean)
    .join('\n\n')
}

/** Names the commits that are not in the notes, so that none is lost. */
function listOthers(commits) {
  const others = commits.filter((commit) => !headingOf(commit))
  const list = (title, found) =>
    found.length > 0 ? ['', title, ...found.map(({ hash, subject }) => `  ${hash} ${subject}`)] : []
  return [
    ...list(
      'Not in the notes:',
      others.filter(({ type }) => type),
    ),
    ...list(
      'Not in the notes, because they are without a type such as "fix:". Users may need to know:',
      others.filter(({ type }) => !type),
    ),
  ]
}

/** Writes the files and updates Cargo.lock. If anything fails, all files are put back. */
function change(root, texts) {
  const before = FILES.map((file) => join(root, file)).map((path) => [
    path,
    existsSync(path) ? readFileSync(path) : undefined,
  ])
  // Ctrl-C stops Cargo. Without this it would also stop us before the files are back.
  process.on('SIGINT', () => {})
  try {
    for (const [file, text] of Object.entries(texts)) writeFileSync(join(root, file), text)
    run('cargo', ['update', '--workspace', '--offline'], root)
  } catch (error) {
    for (const [path, content] of before) {
      if (content) writeFileSync(path, content)
      else rmSync(path, { force: true })
    }
    throw new Error(`${error.message}\nEvery file is as it was.`)
  }
}

function nextCommands(version, branch) {
  const tag = `v${version}`
  const release = branch === 'main' ? `release/${tag}` : branch
  // Only a stable tag needs the Team ID. In the workflow it comes from the same variable.
  const teamId = isStable(version) ? 'APPLE_TEAM_ID=$(gh variable get APPLE_TEAM_ID) ' : ''
  const steps = [
    'Finish the notes in CHANGELOG.md. Rewrite each [draft] line for users, or delete it. Then:',
    ...(branch === 'main' ? [`  git switch -c ${release}`] : []),
    `  git add ${FILES.join(' ')}`,
    `  git commit -m 'chore(release): ${version}'`,
    `  git push -u origin ${release}`,
  ]
  if (isStable(version)) {
    steps.push(
      'Open a pull request and merge it. Merge nothing else before the tag. Then:',
      '  git switch main && git pull --ff-only',
    )
  }
  return [
    ...steps,
    // One command, so that a check that fails leaves no tag. A tag is never used again.
    `  ${teamId}node .github/scripts/check-release.mjs ${tag} &&`,
    `    git tag ${tag} &&`,
    `    git push origin ${tag}`,
  ]
}

/** Stops unless this is what is on origin, and says which branch it is. */
function checkRepository(git) {
  git('fetch', '--tags', 'origin', '+refs/heads/main:refs/remotes/origin/main')
  if (git('status', '--porcelain', '--untracked-files=normal')) {
    throw new Error('There are changes that are not committed. Commit or remove them first.')
  }
  const branch = git('branch', '--show-current').trimEnd()
  if (branch !== 'main' && !branch.startsWith('release/')) {
    const where = branch ? `on the branch "${branch}"` : 'on no branch'
    throw new Error(`You are ${where}. Use main, or a branch whose name starts with release/.`)
  }
  if (git('rev-parse', 'HEAD') !== git('rev-parse', 'refs/remotes/origin/main')) {
    throw new Error('This branch is not at the same commit as origin/main. Bring it up to date.')
  }
  return branch
}

/** The finished notes of a pre-release, read from its tag. Its branch may never be merged. */
function notesOfTag(git, tag) {
  const commit = `refs/tags/${tag}`
  if (!git('ls-tree', '--name-only', commit, 'CHANGELOG.md')) return undefined
  const notes = sectionOf(git('show', `${commit}:CHANGELOG.md`), tag.slice(1))
  return notes && withoutControls(notes)
}

function prepare() {
  const { named, rc, since } = readArguments()
  const root = run('git', ['rev-parse', '--show-toplevel']).trimEnd()
  const git = (...args) => run('git', args, root)

  const branch = checkRepository(git)
  const tags = versionsOf(git('tag', '--list').split('\n')).map((version) => `v${version}`)
  if (since !== undefined && !tags.includes(since)) {
    throw new Error(`There is no version tag "${since}" for --since.`)
  }
  const from = since ?? tags.find((tag) => isStable(tag.slice(1)))
  const commitsSince = (tag) =>
    git('log', '-z', '--no-show-signature', '--format=%h%n%s%n%b', `refs/tags/${tag}..HEAD`)
      .split('\0')
      .filter(Boolean)
      .map(readCommit)
  const commits = from ? commitsSince(from) : []

  const { version, hint, problems } = nextVersion({ named, rc, since, tags, commits })
  if (problems.length > 0) throw new Error(problems.join('\n'))

  const read = (file) => readFileSync(join(root, file), 'utf8')
  const changelog = existsSync(join(root, 'CHANGELOG.md')) ? read('CHANGELOG.md') : '# Changelog\n'
  if (sectionOf(changelog, version) !== undefined) {
    throw new Error(`CHANGELOG.md already has a section for ${version}. Remove it first.`)
  }

  const remarks = hint ? [hint] : []
  const trial = tags.find((tag) => tag.startsWith(`v${version.split('-')[0]}-`))
  const finished = trial && notesOfTag(git, trial)
  if (trial) {
    remarks.push(
      finished
        ? `The notes start with those of ${trial}. Only later commits are drafted.`
        : `${trial} has no notes in its CHANGELOG.md to go on from.`,
    )
  }
  const later = finished ? commitsSince(trial) : commits
  const first = finished || from ? '' : '- [draft] Say what Sortwren does'
  const notes = [finished, first, draftNotes(later)].filter(Boolean).join('\n\n')

  change(root, {
    'package.json': setVersion(
      'package.json',
      read('package.json'),
      /^( {2}"version": ")[^"]*(")/m,
      version,
    ),
    'Cargo.toml': setVersion(
      'Cargo.toml',
      read('Cargo.toml'),
      /^(\[workspace\.package\]\s*$[^[]*?^version\s*=\s*")[^"]+(")/m,
      version,
    ),
    'CHANGELOG.md': addSection(changelog, version, notes),
  })

  return [
    `Prepared ${version}. Nothing is committed yet.`,
    ...remarks,
    ...listOthers(later),
    '',
    'Next:',
    ...nextCommands(version, branch),
  ]
}

try {
  console.log(prepare().join('\n'))
} catch (error) {
  // The first line is ours. The rest may come from another program.
  const [first, ...rest] = error.message.split('\n').filter(Boolean)
  console.error([clean(first), ...rest.map((line) => `  ${clean(line)}`)].join('\n'))
  process.exitCode = 1
}
