// Finds licence texts and copyright lines in a package, and says what is wrong with a text.
import { readdirSync, readFileSync } from 'node:fs'
import { basename, extname, join } from 'node:path'

const LICENCE_FILE = /^(un)?licen[cs]e|^(copying|copyright|notice|authors|patents|ofl)\b/i
const LICENCE_FOLDER = /^licen[cs]es?$/i
/** Files that are code although their name begins like that of a licence. */
const CODE = new Set(
  '.rs .c .h .cc .cpp .m .s .S .js .mjs .ts .asm .py .pl .in .inc .cmake'.split(' '),
)
/** Folders whose files never end up in the app. */
const NOT_SHIPPED = new Set(
  'test tests testdata bench benches examples demos fuzz doc docs ci .github node_modules'.split(
    ' ',
  ),
)

/** Every file below a folder, as paths with forward slashes, in a fixed order. */
export function filesBelow(folder, inside = '') {
  return readdirSync(join(folder, inside), { withFileTypes: true })
    .sort((a, b) => (a.name < b.name ? -1 : 1))
    .flatMap((entry) => {
      const path = inside + entry.name
      if (!entry.isDirectory()) return entry.isFile() ? [path] : []
      return NOT_SHIPPED.has(entry.name) ? [] : filesBelow(folder, `${path}/`)
    })
}

const isLicence = (path) =>
  !CODE.has(extname(path)) &&
  (LICENCE_FILE.test(basename(path)) ||
    path
      .split('/')
      .slice(0, -1)
      .some((part) => LICENCE_FOLDER.test(part)))

const flat = (text) => text.replace(/[\s*#/]+/g, ' ')
const PHRASES = [
  ['Apache-2.0 WITH LLVM-exception', /LLVM Exceptions to the Apache 2\.0 License/i],
  ['Apache-2.0', /Apache License,? Version 2\.0, January 2004.*TERMS AND CONDITIONS/i],
  ['BSD', /Redistribution and use in source and binary forms/i],
  ['Zlib', /provided ['"‘]as-is['"’], without any express or implied warranty/i],
  ['Unicode-3.0', /UNICODE LICENSE V3/i],
  ['Unicode-DFS-2016', /UNICODE, INC\. LICENSE AGREEMENT/i],
  ['BSL-1.0', /Boost Software License/i],
  ['CC0-1.0', /CC0 1\.0 Universal/i],
  ['Unlicense', /This is free and unencumbered software/i],
  ['MPL-2.0', /Mozilla Public License,? Version 2\.0.*1\. Definitions/i],
  [
    'GPL',
    /GNU (LESSER |LIBRARY |AFFERO )?GENERAL PUBLIC LICENSE Version \d.{0,400}Free Software Foundation/i,
  ],
  ['W3C-20150513', /The full text of this NOTICE in a location viewable to users/i],
  ['OFL-1.1', /SIL OPEN FONT LICENSE.*PERMISSION & CONDITIONS/i],
]

/** The licences whose full text this is or contains. */
export function identify(text) {
  const one = flat(text)
  const found = PHRASES.filter(([, phrase]) => phrase.test(one)).map(([id]) => id)
  if (
    !found.some((id) => id.startsWith('Unicode')) &&
    /Permission is hereby granted, free of charge, to any person/i.test(one)
  ) {
    found.push(/The above copyright notice and this permission notice/i.test(one) ? 'MIT' : 'MIT-0')
  }
  if (/Permission to use, copy, modify, and( or)? distribute this software/i.test(one)) {
    found.push(/provided that the above copyright notice/i.test(one) ? 'ISC' : '0BSD')
  }
  const bsd = found.indexOf('BSD')
  if (bsd >= 0) {
    const third = /neither the names? of|names? of .{0,80}may not be used/i.test(one)
    found[bsd] = third ? 'BSD-3-Clause' : 'BSD-2-Clause'
  }
  return found
}

/** Without the sample notices in the Apache and W3C licences, which have blanks on purpose. */
const withoutSample = (text) =>
  text
    .replace(/"This software or document includes material copied[\s\S]*?"/, '')
    .replace(
      /^[ \t]*(APPENDIX: How to apply|To apply the Apache License to your work)[\s\S]*?limitations under the License\.?/gim,
      '',
    )

/** A blank that the authors never filled in, such as `<year>`, or null. */
export function blank(text) {
  const pattern =
    /[<[{](?:yyyy|year|years?|full ?name|name of (?:copyright owner|author)|copyright ?holders?|owner|author)[>\]}]/i
  return pattern.exec(withoutSample(text))?.[0] ?? null
}

const STATEMENT =
  /(?:copyright\s*(?:\(c\)|©|\d{4})|©\s*\d{4}|\(c\)\s*\d{4}|SPDX-FileCopyrightText:).*/i

/** The lines of a licence text that name a holder, without the sample in the Apache licence. */
export const copyrightLines = (text) =>
  withoutSample(text)
    .split('\n')
    .map((line) => line.trim())
    .filter((line) => STATEMENT.test(line) && !blank(line))

export const hasCopyrightLine = (text) => copyrightLines(text).length > 0

/** Copyright statements in the comments of a source file, as they stand there. */
export function statements(source, plain = false) {
  if (!/copyright|©|\(c\)/i.test(source)) return []
  const lines = source.split(/\r?\n/)
  const comment = /^\s*(?:\/\/[/!]?|\/?\*+|#+|;+|@|--|%)\s?|^\s*(?=copyright|©|\(c\)|portions)/i
  const clean = (line) =>
    line
      .replace(comment, '')
      .replace(comment, '')
      .replace(/\*+\/\s*$/, '')
      .trim()
  const found = []
  let block = false
  lines.forEach((line, at) => {
    const inside = block || comment.test(line)
    if (line.includes('/*')) block = true
    if (line.includes('*/')) block = false
    if (!(inside || line.includes('/*')) || (plain && !/^\W*(copyright|©|\(c\))/i.test(line)))
      return
    let text = clean(line.replace(/^\s*\/\*+/, ''))
    if (!STATEMENT.test(text) || text.length > 200) return
    // A statement that ends with the year or a comma goes on in the next line.
    if (/(\d{4}|,|\bor|\band|\ball)$/i.test(text) && lines[at + 1]) {
      const next = clean(lines[at + 1])
      if (next && !STATEMENT.test(next)) text += ` ${next}`
    }
    // Many go on with "See the COPYRIGHT file", cut off by the end of the line.
    if (!blank(text)) found.push(text.replace(/\s*See the( COPYRIGHT)?$/, ''))
  })
  return found
}

const SOURCE = new Set([...CODE, '.md', '.toml'])
const words = (text) => text.toLowerCase().replace(/[^\p{L}\d]+/gu, ' ')

/**
 * The licence texts of a package, unchanged, and the copyright statements in
 * its source files that no text repeats.
 */
export function readTexts(folder, { skip = [], only } = {}) {
  const wanted = (path) =>
    !skip.some((start) => path.startsWith(start)) &&
    (!only || only.some((start) => path.startsWith(start)))
  const files = filesBelow(folder).filter(wanted)
  const texts = files
    .filter(isLicence)
    .map((path) => ({ path, text: readFileSync(join(folder, path), 'utf8') }))
    .filter(({ text }) => text.trim() && !text.includes('\0'))

  const known = words(texts.map(({ text }) => text).join('\n'))
  const lines = new Map()
  for (const path of files) {
    if (isLicence(path) || !SOURCE.has(extname(path)) || basename(path) === 'Cargo.toml') continue
    if (/(^|\/)tests?\.rs$/.test(path)) continue
    const plain = extname(path) === '.md'
    for (const line of statements(readFileSync(join(folder, path), 'utf8'), plain)) {
      const key = words(line).trim()
      if (!known.includes(key) && !lines.has(key)) lines.set(key, line)
    }
  }
  return { texts, lines: [...lines.values()] }
}
