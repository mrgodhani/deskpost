import { readFileSync } from 'node:fs'
import { describe, expect, it } from 'vitest'
import agent from '@/lib/sample/agent.json'

/**
 * What the documents and the interface promise about agent access. A change that makes one of
 * these sentences untrue has to change the sentence here too, in the same change, and so cannot
 * pass unseen. The lists are fixed on purpose: add to them, and take from them only together
 * with the code that made the sentence untrue.
 */

/** A file as a person reads it: one line, plain quotes, no marks for bold or code. */
const read = (path: string) => plain(readFileSync(path, 'utf8'))
const plain = (text: string) =>
  text
    .replaceAll(/[‘’]/g, "'")
    .replaceAll(/[“”]/g, '"')
    .replaceAll(/\*\*|`/g, '')
    .replaceAll(/\s+/g, ' ')

const PRIVACY = ['docs/privacy.md', 'docs/privacy-details.md']
const DOCUMENTS = [...PRIVACY, 'SECURITY.md', 'README.md']
const AGENT_INTERFACE = [
  'src/components/settings/Agents.vue',
  'src/components/settings/AgentLog.vue',
  'src/components/settings/agents/AgentRow.vue',
  'src/components/settings/agents/NewAgent.vue',
  'src/components/settings/agents/Command.vue',
  'src/components/settings/agents/LogRow.vue',
  'src/components/mail/AgentLine.vue',
]
const INTERFACE = [
  ...AGENT_INTERFACE,
  'src/components/Welcome.vue',
  'src/components/settings/AiProviders.vue',
  'src/components/settings/Privacy.vue',
]

const { limits } = agent
const n = (value: number) => value.toLocaleString('en')

/**
 * Sentences that were true of all AI before an agent could be added, and are now true only of
 * Sortwren's own AI. None may stand as it was. Each pattern leaves the scoped sentence alone.
 */
const NO_LONGER_TRUE: [RegExp, string[]][] = [
  [/(?<!own )AI never sends, deletes or archives mail/, PRIVACY],
  [/You confirm each request/, PRIVACY],
  [/Attachments themselves are never sent/, PRIVACY],
  [/(?<!own )AI works only with your own key/, PRIVACY],
  [/(?<!own )AI is off until you set it up/, PRIVACY],
  [/\bIt never sends, moves or deletes mail/, ['README.md']],
  [/shows you an AI request before it is sent/, ['README.md']],
  [/(?<!own )AI is off until you add your own key/, ['README.md']],
  [/- AI requests:/, ['SECURITY.md']],
  [/which is why there is a preview/, ['SECURITY.md']],
  [/before it is sent, unless you turn on automatic sorting\.(?! An agent you add)/, INTERFACE],
  [/- AI sends only the bytes|AI output never sends/, ['CLAUDE.md']],
]

/** What no text may say, of agents or of anything else: the spec's "Never" list. */
const NEVER_SAID = [
  /\bthe only (mail )?app\b/i,
  /\bSortwren is the only\b/i,
  /compan(y|ies)[^.]* (will|does|do) not train/i,
  /(sign-in mail|sensitive details) (is|are) never (handed over|given|shown)/i,
  /\bcoming soon\b/i,
]

/** Sentences that must stand, word for word, in each file. */
const STANDS: Record<string, string[]> = {
  'docs/privacy.md': [
    'Last updated 29 December 2026',
    '## AI agents on your computer',
    "Sortwren's own AI is off until you set it up.",
    "Sortwren's own AI works only with your own key",
    'Agent access is off until you turn it on.',
    'An agent cannot send mail.',
    'There is no preview of what an agent reads.',
    "What an agent reads goes on to the company that runs the agent's model, under that company's terms.",
    'Sortwren sends that company nothing itself.',
    'It does not know which company that is, sets no privacy control there and cannot see where the mail goes.',
    'It cannot stop the agent from passing the mail on with its other tools.',
    'Sortwren can miss some of these.',
    'Sortwren limits what the agent can then do. It cannot stop the attempt.',
    'Such text can be in a part of a message that you do not see in the window.',
    'A search can confirm a detail that the agent already knows or guesses whole.',
    'Email addresses and phone numbers are not hidden from an agent',
    'the SHA-256 of its key, not the key itself',
    'Nothing about your use of agents is sent to me or to anyone else by Sortwren.',
    'It is not encrypted on the way, because it never leaves your computer.',
    'except entries that are new since you last opened the list. Opening it counts every entry up to then as seen.',
    `When more than ${n(limits.listed)} are new, agents can search, read, change and draft nothing until you open it. An agent can still undo its own changes.`,
  ],
  'docs/privacy-details.md': [
    'Last updated 29 December 2026',
    '## AI agents on your computer',
    "Sortwren's own AI never sends, deletes or archives mail.",
    'Agent access is off until you turn it on.',
    'An agent cannot send mail.',
    'There is no preview of what an agent reads.',
    "What an agent reads goes on to the company that runs the agent's model, under that company's terms.",
    'Sortwren sends that company nothing itself.',
    'It does not know which company that is, sets no privacy control there and cannot see where the mail goes.',
    'It cannot stop the agent from passing the mail on with its other tools.',
    'Sortwren can miss some of these.',
    'so nothing catches a miss',
    'An agent that can also browse could ask a site for a password reset and read the mail if Sortwren misses it.',
    'A search can confirm a detail that the agent already knows or guesses whole.',
    'Hiding the end of a link does not stop words from finding the message',
    'Sortwren limits what the agent can then do. It cannot stop the attempt.',
    'Such text can be in a part of a message that you do not see in the window.',
    'The plain text of a message, never its HTML. For a message that came without plain text, the text is made from its HTML, and can hold words that the window does not show you.',
    'Email addresses and phone numbers are not hidden from an agent',
    'the SHA-256 of its key, not the key itself',
    'It does not hold the text that was handed over.',
    'Sortwren makes no connection for agents and listens on no network port.',
    'It is not encrypted on the way, because it never leaves your computer.',
    'Nothing about your use of agents is sent to me or to anyone else by Sortwren.',
    'While agent access is off, nothing listens.',
    "The key in an agent's own settings stays behind and opens nothing.",
    'Erasing leaves agent access off.',
    'It does not take back what an agent has already read.',
    `In any ${limits.minutes} minutes an agent can make at most ${n(limits.searches)} searches, read ${n(limits.reads)} conversations, change ${n(limits.changes)} and write or change ${n(limits.drafts)} drafts.`,
    `After ${n(limits.changesBeforeReview)} changed conversations it can change nothing more until you have opened the list of what agents did.`,
    `A change can be undone for ${limits.undoHours} hours`,
    `about ${n(limits.listed)} entries`,
    'An entry that is new since you last opened the list stays until you open it.',
    'Opening the list counts every entry up to then as seen, also the ones further down that were not on the screen.',
  ],
  'SECURITY.md': [
    "Sortwren's own AI requests:",
    'Agent access:',
    'a program that connects while agent access is off, without a valid key, or as another user of the computer',
    'an agent that reads or changes mail beyond the level it was given, or before the user agreed to it for that account',
    'sign-in mail or a detail that Sortwren recognises and that reaches an agent all the same, through any tool',
    'a draft by an agent with Bcc, with a file, or with recipients the agent chose for a reply',
    'anything that an agent sends',
    'a read or a change that is missing from the list of what agents did',
    "an agent's key in the database, a log, an error or the arguments of the helper",
    'A message that talks an agent into something within the level you gave it.',
    'Sign-in mail or a sensitive detail that Sortwren fails to recognise before an agent reads it.',
    'for agents there is no preview',
    'SORTWREN_AGENT_KEY',
  ],
  'README.md': [
    'shows you each request of its own AI before it is sent',
    "Sortwren's own AI never sends, moves or deletes mail.",
    'It cannot send mail.',
    "It reads without a preview, and what it reads goes to the company behind the agent, under that company's terms.",
    'Sortwren can miss some',
    'An agent you add connects to Sortwren on your computer',
    'docs/images/mail-path-dark.svg',
    'docs/images/mail-path-light.svg',
  ],
  'src/components/Welcome.vue': [
    'Off until you turn it on. You see each request before it is sent, unless you turn on automatic sorting. An agent you add reads mail without a preview, in the accounts you choose.',
  ],
  'src/components/settings/AiProviders.vue': [
    "Sortwren's own AI is off until you add a key.",
    'An agent you add does not use these keys, and what it reads goes to its own company: see Agents.',
  ],
  'src/components/settings/Privacy.vue': [
    "Every request of Sortwren's own AI that carried mail",
    'What agents read is listed under Agents.',
    'agent access and the list of what agents did',
  ],
  'src/components/settings/Agents.vue': [
    "Mail that an agent reads goes to the company behind the agent, under that company's terms. Sortwren cannot see where it goes.",
    'Off. Nothing waits for agents, and none can connect.',
    'What no agent can do',
    'Sortwren also holds back sign-in mail and replaces card numbers and the like where it recognises them. It can miss some, and there is no preview.',
    "What Sortwren cannot control: what an agent's company does with the mail it reads.",
    'Let AI agents on this computer connect to Sortwren?',
    'No agent can read anything until you add it and give it access to an account.',
    'Agent access is not available in this version of Sortwren yet. The Mac app and the .deb package for Linux have it.',
  ],
  'PRODUCT.md': [
    'but none that is new since the user last opened the list; opening it counts every entry up to then as seen',
    `Past ${n(limits.listed)} new entries agents can search, read, change and draft nothing until the list is opened (undo still works).`,
  ],
  'docs/architecture.md': [
    'so "seen" means listed before the list was last opened, and no more',
    "so nothing more leaves, and what is still read is refused at the gate's first step",
  ],
  'src/components/settings/agents/AgentRow.vue': [
    "under that company's terms. Sortwren cannot see where it goes and shows no preview.",
    "It may include other people's information.",
    'Nothing it did is undone, and its drafts stay. The key in its own settings stays behind and opens nothing.',
    'The key it has now ends at once.',
  ],
  'src/components/settings/agents/NewAgent.vue': ['A new agent has no access to any account.'],
  'src/components/settings/agents/Command.vue': [
    "This holds the agent's key, and Sortwren shows it only once.",
    'Any program that runs as you and can read',
  ],
  'src/components/settings/AgentLog.vue': [
    'The list is stored only on this computer',
    'It undoes nothing, and no change in the list can be undone afterwards.',
  ],
}

/**
 * "Seen" is a marker, not a look: opening the list counts every entry up to then as seen,
 * whatever part of it was on the screen. So no text may say that an entry stays until the person
 * has seen or looked at it, or that an agent cannot push what it did out of the list.
 */
const ABOUT_THE_LIST = [
  ...PRIVACY,
  ...AGENT_INTERFACE,
  'PRODUCT.md',
  'docs/architecture.md',
  'crates/core/src/store/agents/log.rs',
  'crates/core/src/store/agents/limits.rs',
  'crates/core/src/model.rs',
  'src/lib/types.ts',
]
const SEEN_TOO_MUCH: [RegExp, string[]][] = [
  [/(have|has) not (yet )?(seen|looked at)/, ABOUT_THE_LIST],
  [/before you have seen/, ABOUT_THE_LIST],
  [/push(es)? [^.]* out of the list/, ABOUT_THE_LIST],
  [/no agent('s work)? (can|may) empty/, ABOUT_THE_LIST],
  [/unseen/, [...PRIVACY, ...AGENT_INTERFACE, 'PRODUCT.md']],
]

/**
 * Sentences that said more than the app does: not every refusal of an agent is listed. One from
 * a paused agent leaves no entry, and neither does one of a call for its accounts or categories.
 */
const SAID_TOO_MUCH: [RegExp, string[]][] = [
  ...SEEN_TOO_MUCH,
  [/(?<!most )calls that (it|Sortwren) refused/, [...PRIVACY, ...AGENT_INTERFACE]],
  [/(each|every) refusal/, [...PRIVACY, ...AGENT_INTERFACE, 'PRODUCT.md']],
]

/** Where the list of what agents did is described, and what each place says is not in it. */
const NOT_LISTED: Record<string, string[]> = {
  'src/components/settings/AgentLog.vue': [
    'most calls that Sortwren refused it',
    'Some refused calls leave no entry: one from a paused agent, one with a wrong key, and one that asks for its accounts or categories.',
  ],
  'PRODUCT.md': [
    'and most refusals of such a call',
    "Not listed: a refused call from a paused agent or with a wrong key, and a refused call for an agent's accounts or categories.",
  ],
  'docs/privacy.md': [
    'most calls that Sortwren refused once it knew the agent',
    "A call with a wrong key, from a paused agent, or made while agent access is off or while Sortwren closes, installs an update or erases everything is refused without an entry. So is a refused call for the agent's accounts or categories.",
  ],
  'docs/privacy-details.md': [
    'most calls that it refused once it knew the agent and had taken the call up',
    'Some refusals leave no entry: a wrong key, a paused agent, agent access being off, Sortwren closing, installing an update or erasing everything, a problem with the mail file, too many calls waiting, too many agents connected, or an id from before you erased everything.',
    'Two calls are not listed at all, answered or refused: the one for the accounts an agent may use, and the one for your categories.',
  ],
  'docs/architecture.md': [
    'accounts and categories are not listed among what agents did, answered or refused.',
  ],
}

describe('the documents', () => {
  it('say which refusals are not in the list of what agents did, wherever they describe it', () => {
    const left = SAID_TOO_MUCH.flatMap(([pattern, files]) =>
      files.filter((path) => pattern.test(read(path))).map((path) => `${path}: ${pattern.source}`),
    )
    expect(left).toEqual([])
    const missing = Object.entries(NOT_LISTED).flatMap(([path, sentences]) => {
      const text = read(path)
      return sentences.filter((s) => !text.includes(plain(s))).map((s) => `${path}: ${s}`)
    })
    expect(missing).toEqual([])
  })

  it('leave no sentence standing that agent access made untrue', () => {
    const left = NO_LONGER_TRUE.flatMap(([pattern, files]) =>
      files.filter((path) => pattern.test(read(path))).map((path) => `${path}: ${pattern.source}`),
    )
    expect(left).toEqual([])
  })

  it('say what holds for agents, word for word', () => {
    const missing = Object.entries(STANDS).flatMap(([path, sentences]) => {
      const text = read(path)
      return sentences.filter((s) => !text.includes(plain(s))).map((s) => `${path}: ${s}`)
    })
    expect(missing).toEqual([])
  })

  it('carry the heading and the date of the change in both privacy pages', () => {
    for (const path of PRIVACY) {
      const lines = readFileSync(path, 'utf8').split('\n')
      expect(lines, path).toContain('## AI agents on your computer')
      expect(lines, path).toContain('Last updated 29 December 2026')
    }
  })

  it('never say what Sortwren cannot know or keep', () => {
    const said = [...DOCUMENTS, ...INTERFACE].flatMap((path) =>
      NEVER_SAID.filter((pattern) => pattern.test(read(path))).map(
        (pattern) => `${path}: ${pattern.source}`,
      ),
    )
    expect(said).toEqual([])
  })

  it('list in the privacy details everything the settings say no agent can do', () => {
    const source = readFileSync('src/components/settings/Agents.vue', 'utf8')
    const list = /const NEVER = \[([^\]]+)\]/.exec(source)?.[1] ?? ''
    const never = [...list.matchAll(/'([^']+)'/g)].map((m) => m[1]!)
    expect(never.length).toBeGreaterThanOrEqual(9)
    const details = read('docs/privacy-details.md')
    expect(never.filter((line) => !details.includes(line))).toEqual([])
  })

  it('name the levels as the settings do', () => {
    const row = read('src/components/settings/agents/AgentRow.vue')
    const names = ['No access', 'Read', 'Read and organise', 'Read, organise and draft']
    expect(agent.levels).toHaveLength(names.length)
    for (const path of PRIVACY) {
      const text = read(path)
      for (const name of names) {
        expect(text, `${path}: ${name}`).toContain(`"${name}"`)
        expect(row, name).toContain(name)
      }
    }
  })

  it('say the fixed sentence about withheld mail as the app says it to an agent', () => {
    expect(agent.withheld).toBe(
      'Mail with sign-in codes, password resets, passwords or keys is never included, so this list may be incomplete.',
    )
    expect(agent.keyBegins).toBe('sortwren_agent_')
  })
})

describe('the pictures of where mail goes', () => {
  const words = (path: string) =>
    [...readFileSync(path, 'utf8').matchAll(/<(?:text|title)[^>]*>([^<]+)</g)].map((m) => m[1]!)
  const light = words('docs/images/mail-path-light.svg')
  const dark = words('docs/images/mail-path-dark.svg')

  it('say the same in light and dark', () => {
    expect(dark).toEqual(light)
  })

  it('show the path of an agent with its limit', () => {
    for (const text of [
      'Your AI agent',
      'Only if you add it',
      'No preview',
      'What the agent reads',
      'The agent’s company',
    ])
      expect(light).toContain(text)
    expect(read('README.md')).toContain(
      "An AI agent connects to Sortwren only if you add it, and what it reads goes on to the agent's company without a preview",
    )
  })
})
