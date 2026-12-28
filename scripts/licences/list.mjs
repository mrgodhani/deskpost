// Turns packages, reviewed choices and texts into the list, and names every problem at once.
import { alternatives, choices as acceptable, isAccepted } from './expression.mjs'
import { blank, copyrightLines, hasCopyrightLine, identify } from './texts.mjs'

export const NO_LINE = 'The package contains no copyright line.'

const words = (text) => text.toLowerCase().replace(/[^\p{L}\d]+/gu, ' ')
const inLicenceFolder = (path) => /^licen[cs]es?\//i.test(path)
const lines = (text) => text.replaceAll('\r\n', '\n')

/**
 * Picks the licence and the texts that belong to it. Where the best licence
 * has no usable text and another one that is offered has, it takes that one.
 */
function pick(expression, texts, options) {
  const offered = new Set(alternatives(expression).flat())
  const tries = acceptable(expression, options).map((ids) => {
    const wanted = texts.filter(({ path, text }) => {
      const own = identify(text)
      // Something else than the choice, such as a notice or the text for one part, always stays.
      const isChoice =
        own.some((id) => offered.has(id)) && (!path.includes('/') || inLicenceFolder(path))
      return !isChoice || own.some((id) => ids.includes(id))
    })
    const has = new Set(wanted.flatMap(({ text }) => identify(text)))
    const problems = ids
      .filter((id) => !has.has(id))
      .map(
        (id) =>
          `has no licence text for ${id}. Copy it from its public source into scripts/licences/texts and add it to choices.json`,
      )
    for (const { path, text } of wanted) {
      const foreign = identify(text).find((id) => !isAccepted(id, options))
      if (foreign)
        problems.push(
          `has a text of the licence ${foreign} (${path}), which is not on the list of accepted ones. Ask the owner, or skip it in choices.json if that part is not in the app`,
        )
      const gap = blank(text)
      if (gap)
        problems.push(
          `has a text with the blank ${gap} (${path}). Look for the real line in its public source`,
        )
    }
    return { ids, wanted, problems }
  })
  return tries.find((t) => t.problems.length === 0) ?? tries[0]
}

/** One entry of the list, or the reasons why there can be none. */
export function entry(item, { copied = () => '' } = {}) {
  const { choice = {} } = item
  const problems = []
  const texts = [
    ...(item.texts ?? []),
    ...(choice.add ?? []).map((path) => ({ path: `texts/${path}`, text: copied(path) })),
  ].map(({ path, text }) => ({ path, text: lines(text) }))
  const publicDomain = choice.publicDomain === true
  const declared = publicDomain ? 'Public domain' : (choice.licence ?? item.licence)
  let picked = { ids: [], wanted: texts, problems: [] }
  try {
    if (!publicDomain) picked = pick(declared, texts, { font: item.font, also: choice.also })
  } catch (error) {
    problems.push(`${error.message}. Ask the owner before it is accepted`)
  }
  problems.push(...picked.problems)

  const known = words(picked.wanted.map(({ text }) => text).join('\n'))
  // A licence that was not chosen can still be the only place that names the holder.
  const others = texts
    .filter((t) => !picked.wanted.includes(t))
    .flatMap(({ text }) => copyrightLines(text))
  const statements = [...new Set([...others, ...(item.lines ?? [])])].filter(
    (line) => !known.includes(words(line).trim()),
  )
  const notes = []
  if (picked.ids.includes('MPL-2.0')) {
    notes.push(`The exact source code of this version is at ${item.download ?? item.source}.`)
  }
  if (choice.note) notes.push(choice.note)
  if (
    !publicDomain &&
    statements.length === 0 &&
    !picked.wanted.some((t) => hasCopyrightLine(t.text))
  ) {
    if (item.authors?.length > 0)
      notes.push(`Authors: ${item.authors.map((a) => a.replace(/\s*<.*>/, '')).join(', ')}`)
    notes.push(NO_LINE)
  }
  return {
    problems: problems.map((problem) => `${item.name} ${item.version} ${verb(problem)}.`),
    entry: {
      name: item.name,
      version: item.version,
      licence: picked.ids.join(' AND ') || declared,
      ...(picked.ids.length > 0 && declared !== picked.ids.join(' AND ') && { offered: declared }),
      systems: item.systems,
      source: item.source,
      notes,
      statements,
      texts: picked.wanted.map(({ text }) => text.replace(/^\n+|\s+$/g, '')),
    },
  }
}
const verb = (problem) => (problem.startsWith('has ') ? problem : `cannot be listed: ${problem}`)

/** What is out of date or unanswered in the reviewed choices themselves. */
export function reviewProblems({ choices, shipped, building, files, rust, workflows }) {
  const problems = []
  const versions = new Map()
  for (const p of [...shipped, ...building]) {
    versions.set(p.name, [...(versions.get(p.name) ?? []), p.version])
  }
  for (const [name, choice] of Object.entries(choices.packages)) {
    const inUse = versions.get(name)
    if (!inUse) {
      problems.push(`${name} has a reviewed choice, but is not used. Remove it from choices.json.`)
    } else if (choice.version && !inUse.includes(choice.version)) {
      problems.push(
        `${name} ${inUse.join(', ')} is in use, but version ${choice.version} was reviewed. ` +
          'Look at its licence texts again and update choices.json.',
      )
    } else if (choice.add && !choice.version) {
      problems.push(`${name} has copied texts in choices.json, but no version that they belong to.`)
    }
    if (!choice.why) problems.push(`${name} has a choice without a reason in choices.json.`)
  }

  const answered = new Set(choices.buildOnly.flatMap((group) => group.names))
  for (const { name, version } of building) {
    if (!answered.has(name) && !choices.packages[name]?.systems) {
      problems.push(
        `${name} ${version} is only used for building, and nobody has said whether its code ends up in the app. ` +
          'Add it to buildOnly in choices.json, or to packages with its systems.',
      )
    }
  }

  for (const part of choices.parts) {
    const [name, version] = part.with
    const inUse = name === 'rust' ? [rust] : (versions.get(name) ?? [])
    if (!inUse.includes(version)) {
      problems.push(
        `${part.name} was reviewed for ${name} ${version}, but ${inUse.join(', ') || 'none'} is in use. ` +
          'Look at its notices again and update choices.json.',
      )
    }
  }
  if (rust !== choices.rust) {
    problems.push(
      `Rust ${rust} is in use, but the notices of ${choices.rust} were reviewed. ` +
        `Build with ${choices.rust}, or review the new version. See docs/release.md.`,
    )
  }
  for (const [file, version] of Object.entries(workflows)) {
    if (version !== choices.rust) {
      problems.push(
        `${file} builds with Rust ${version}, but the notices of ${choices.rust} were reviewed.`,
      )
    }
  }

  const used = new Set(
    [...Object.values(choices.packages), ...choices.parts].flatMap((c) => c.add ?? []),
  )
  for (const file of files) {
    if (!used.has(file)) problems.push(`scripts/licences/texts/${file} is not used. Remove it.`)
    if (!choices.texts[file])
      problems.push(`scripts/licences/texts/${file} does not say where it is from.`)
  }
  for (const file of used) {
    if (!files.includes(file)) problems.push(`scripts/licences/texts/${file} is missing.`)
  }
  return problems
}

/** Parts that the usual tools miss. The list must show each one's own line. */
export const REQUIRED = [
  ['SQLCipher', /Copyright \(c\) \d{4}, ZETETIC LLC/],
  ['SQLite', /The author disclaims copyright to this source code/],
  ['OpenSSL', /Copyright [\d-]+ The OpenSSL Project Authors/],
  ['Rust standard library', /Copyright \(c\) The Rust Project Contributors/],
  ['addr2line', /Copyright \(c\) 2016-2018 The gimli Developers/],
  ['object', /Copyright \(c\) 2015 The Gimli Developers/],
  ['miniz_oxide', /Copyright \(c\) \d{4} Frommi/],
  ['adler2', /Permission is hereby granted, free of charge/],
  ['Microsoft WebView2 loader', /Copyright \(C\) Microsoft Corporation/],
  [
    'futures-channel',
    /Copyright \(c\) 2010-2011 Dmitry Vyukov[\s\S]*Redistributions in binary form/,
  ],
  ['@fontsource-variable/inter', /Copyright 2020 The Inter Project Authors/],
  ['tailwindcss', /Copyright \(c\) Tailwind Labs/],
  ['vite', /Copyright \(c\) 2019-present, VoidZero/],
  ['rolldown', /Copyright \(c\) 2024-present VoidZero/],
  ['tslib', /Copyright \(c\) Microsoft Corporation/],
]

export function missingParts(entries, required = REQUIRED) {
  return required
    .filter(
      ([name, line]) =>
        !entries.some(
          (e) => e.name === name && [...e.texts, ...e.statements].some((text) => line.test(text)),
        ),
    )
    .map(([name, line]) => `${name} is missing, or has lost its own line (${line.source}).`)
}

/** Repeated texts are stored once, which makes the list about a quarter of its size. */
export function pack(entries, madeFrom) {
  const texts = []
  const place = new Map()
  const index = (text) => {
    if (!place.has(text)) place.set(text, texts.push(text) - 1)
    return place.get(text)
  }
  return {
    madeFrom,
    texts,
    entries: entries.map((e) => ({ ...e, texts: e.texts.map(index) })),
  }
}

export const HEADING =
  'Sortwren contains software by others. This is that software, with its licences. ' +
  'Not every part is in every version: each entry names the systems it is for.'

export function asText(entries) {
  const rule = '='.repeat(78)
  const parts = entries.map((e) =>
    [
      rule,
      `${e.name} ${e.version}`,
      `Licence: ${e.licence}${e.offered ? ` (chosen from: ${e.offered})` : ''}`,
      `In the version for: ${e.systems.join(', ')}`,
      ...(e.source ? [`Source: ${e.source}`] : []),
      rule,
      ...e.notes,
      ...e.texts.flatMap((text) => ['', text]),
      ...(e.statements.length > 0
        ? ['', 'Copyright lines in its source files:', ...e.statements.map((s) => `  ${s}`)]
        : []),
      '',
    ].join('\n'),
  )
  return `Licences of other software in Sortwren\n\n${HEADING}\n\n${parts.join('\n')}`
}
