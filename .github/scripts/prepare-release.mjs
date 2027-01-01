// Prepares a release: raises the version in every file, writes its notes from the commits, and
// opens the pull request. Merging that one starts the release. It never tags. A pre-release is
// only written to the files. Run with: pnpm release:prepare [version] [--rc] [--since tag]
import { spawnSync } from 'node:child_process'
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { parseArgs } from 'node:util'
import { notesFor, sectionsOf } from './release-notes.mjs'
import {
  clean,
  isStable,
  nextVersion,
  readCommit,
  versionsOf,
  withoutControls,
  withoutReverted,
} from './version.mjs'

const FILES = ['CHANGELOG.md', 'Cargo.lock', 'Cargo.toml', 'package.json']

// A commit goes under the first heading that fits.
const HEADINGS = [
  ['Changes you need to act on', ({ breaking }) => breaking],
  ['New', ({ type }) => type === 'feat'],
  ['Fixed', ({ type }) => type === 'fix'],
  ['Faster', ({ type }) => type === 'perf'],
]
// Ends the notes of every stable release, for people who come to the release page to download.
const DOWNLOADS = `### Which file to download

- **Mac:** the file that ends in \`.dmg\`, for macOS 13.3 or later, on Apple silicon and Intel. If you have Deskpost already, you can also update in Settings, under About.
- **Debian and Ubuntu:** the file that ends in \`.deb\`, for Ubuntu 22.04 or later on a 64-bit Intel or AMD computer. It needs GNOME Keyring or KWallet. On Ubuntu 22.04 it has to be GNOME Keyring, because KWallet there is too old. If you have Deskpost already, install it over that.
- **Windows:** there is no version for Windows yet.

Please report problems at https://github.com/mrgodhani/deskpost/issues, without private mail in them.`

const DATABASES = 'crates/core/tests/released'

const headingOf = (commit) => HEADINGS.find(([, fits]) => fits(commit))?.[0]

/** Runs a program without a shell, so that nothing in an argument is interpreted. */
function run(command, args, cwd, env = process.env) {
  const { status, signal, error, stdout, stderr } = spawnSync(command, args, {
    cwd,
    env,
    encoding: 'utf8',
    maxBuffer: Infinity,
    stdio: ['inherit', 'pipe', 'pipe'],
  })
  if (status === 0) return stdout
  const reason = error?.message ?? (signal ? `It was stopped by ${signal}.` : stderr)
  throw new Error(`This command failed: ${command} ${args.join(' ')}\n${reason}`, { cause: reason })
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

/** Text of a commit as Markdown that release-notes.mjs accepts: no HTML, image or @name. */
const publishable = (text) =>
  text
    // Markdown would show an entity as it is written there.
    .replace(/`([^`]*[&<][^`]*)`/g, '$1')
    .replaceAll('&', '&amp;')
    .replaceAll('<', '&lt;')
    .replace(/!+\[/g, '[')
    .replace(/(?<![a-z\d])@+(?=[a-z\d])/gi, '')

/** One line of the notes, with the pull request it came from, or else the commit. */
function entryOf({ text, subject, hash }) {
  const number = / \(#\d+\)$/
  const source = number.exec(subject)?.[0] ?? ` (${hash})`
  // Only a plain word gets a capital letter, not a name such as macOS.
  const sentence = text.replace(number, '').replace(/^[a-z]+(?=[\s,]|$)/, (word) => {
    return word[0].toUpperCase() + word.slice(1)
  })
  return `- ${publishable(sentence)}${source}`
}

function writeNotes(commits) {
  return HEADINGS.map(([heading]) => {
    const entries = commits.filter((commit) => headingOf(commit) === heading).map(entryOf)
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

/**
 * Records the database of the last release with the code at its tag, if that was not done yet.
 * Without it the tests stop at the next version. Returns the new files.
 */
function recordDatabase(root, git, tag) {
  const files = ['db', 'json'].map((kind) => `${DATABASES}/${tag.slice(1)}.${kind}`)
  if (!existsSync(join(root, DATABASES)) || existsSync(join(root, files[0]))) return []
  console.log(`Recording the database of ${tag}. This can take a few minutes.`)
  const folder = mkdtempSync(join(tmpdir(), 'deskpost-release-'))
  const code = join(folder, 'code')
  try {
    git('worktree', 'add', '--detach', code, `refs/tags/${tag}`)
    const test = [
      // By its folder: the package had another name up to 0.1.1.
      '--manifest-path',
      'crates/core/Cargo.toml',
      '--test',
      'released',
      'record',
      '--',
      '--exact',
      '--ignored',
    ]
    // Not the target folder of the repository: Cargo would then take this old code for the present.
    const env = { ...process.env, CARGO_TARGET_DIR: join(folder, 'target') }
    run('cargo', ['test', '--locked', ...test], code, env)
    for (const file of files) cpSync(join(code, file), join(root, file))
  } finally {
    rmSync(folder, { recursive: true, force: true })
    git('worktree', 'prune')
  }
  return files
}

/** Commits, pushes and opens the pull request. After a failure it names what is left to do. */
function openPullRequest({ root, version, branch, files, others }) {
  const release = branch === 'main' ? `release/v${version}` : branch
  const title = `chore(release): ${version}`
  const body = [
    `Merging this releases ${version}: when CI has passed on \`main\`, it makes the tag \`v${version}\` and starts the release. Signing waits for the owner's approval, and only the owner publishes the draft.`,
    '',
    'The notes in `CHANGELOG.md` come from the commits and become public. Change them in this branch if a line does not say enough.',
    '',
    '**Merge nothing else before this.** It would be released without a note. If that happened, close this, delete the branch and run `pnpm release:prepare` again.',
    ...others.map((line) => publishable(line).replace(/^ {2}/, '- ')),
  ].join('\n')
  // Each with how a person would type it.
  const steps = [
    ...(branch === 'main' ? [[`git switch -c ${release}`, 'git', 'switch', '-c', release]] : []),
    [`git add ${files.join(' ')}`, 'git', 'add', ...files],
    [`git commit -m '${title}'`, 'git', 'commit', '-m', title],
    [`git push -u origin ${release}`, 'git', 'push', '-u', 'origin', release],
    [
      'gh pr create --base main --fill',
      ...['gh', 'pr', 'create', '--base', 'main', '--head', release],
      ...['--title', title, '--body', body],
    ],
  ]
  let output = ''
  for (const [index, [, command, ...args]] of steps.entries()) {
    try {
      output = run(command, args, root)
    } catch (error) {
      // Not the whole command, as it has the text of the pull request in it.
      const left = steps.slice(index).map(([typed]) => typed)
      throw new Error(
        `The files are ready, but this failed: ${left[0]}\n${error.cause}\nWhat is left to do:\n${left.join('\n')}`,
      )
    }
  }
  return output.trim()
}

/** A pre-release is tagged by hand, on a branch that need not be merged. */
function trialCommands(version, branch) {
  const tag = `v${version}`
  const release = branch === 'main' ? `release/${tag}` : branch
  return [
    'Read the notes in CHANGELOG.md. Then:',
    ...(branch === 'main' ? [`  git switch -c ${release}`] : []),
    `  git add ${FILES.join(' ')}`,
    `  git commit -m 'chore(release): ${version}'`,
    `  git push -u origin ${release}`,
    // One command, so that a check that fails leaves no tag. A tag is never used again.
    `  node .github/scripts/check-release.mjs ${tag} &&`,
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
    withoutReverted(
      git('log', '-z', '--no-show-signature', '--format=%h%n%s%n%b', `refs/tags/${tag}..HEAD`)
        .split('\0')
        .filter(Boolean)
        .map(readCommit),
    )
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
        ? `The notes start with those of ${trial}. Only later commits are added.`
        : `${trial} has no notes in its CHANGELOG.md to go on from.`,
    )
  }
  const later = finished ? commitsSince(trial) : commits
  const first = finished || from ? '' : 'The first release.'
  const downloads = isStable(version) ? DOWNLOADS : ''
  const notes = [finished, first, writeNotes(later), downloads].filter(Boolean).join('\n\n')
  const newChangelog = addSection(changelog, version, notes)
  const unfit = notesFor(newChangelog, `v${version}`).problems
  if (unfit.length > 0) throw new Error(unfit.join('\n'))

  const release = `release/v${version}`
  if (branch === 'main' && git('branch', '--list', release)) {
    throw new Error(`The branch ${release} exists already. Delete it first.`)
  }

  const texts = {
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
    'CHANGELOG.md': newChangelog,
  }
  const databases = isStable(version) && from ? recordDatabase(root, git, from) : []
  try {
    change(root, texts)
  } catch (error) {
    for (const file of databases) rmSync(join(root, file))
    throw error
  }

  const others = listOthers(later)
  if (!isStable(version)) {
    return [
      `Prepared ${version}. Nothing is committed yet.`,
      ...remarks,
      ...others,
      '',
      'Next:',
      ...trialCommands(version, branch),
    ]
  }
  const files = [...FILES, ...databases]
  const address = openPullRequest({ root, version, branch, files, others })
  return [`Prepared ${version}: ${address}`, ...remarks, ...others, '', 'Merge it to release.']
}

try {
  console.log(prepare().join('\n'))
} catch (error) {
  // The first line is ours. The rest may come from another program.
  const [first, ...rest] = error.message.split('\n').filter(Boolean)
  console.error([clean(first), ...rest.map((line) => `  ${clean(line)}`)].join('\n'))
  process.exitCode = 1
}
