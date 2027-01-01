import { flushPromises } from '@vue/test-utils'
import { afterEach, beforeEach, describe, expect, it, onTestFinished, vi } from 'vitest'
import type { Backend } from '@/lib/api'
import { AGENT, type SampleAgent } from '@/lib/sample/agent'
import { createSampleBackend } from '@/lib/sample/backend'
import {
  changed,
  happened,
  LISTED,
  listed,
  narrowed,
  UNDO_HOURS,
} from '@/components/settings/agents/log'
import type { Account, AgentLogEntry, AgentsState, Draft, ThreadAction } from '@/lib/types'
import { useMail } from '@/stores/mail'
import { useCompose } from '@/stores/compose'
import { useSettings } from '@/stores/settings'
import { useUi } from '@/stores/ui'
import {
  announcer,
  click,
  control,
  dialog,
  fill,
  held,
  leave,
  region,
  settle,
  start,
  text,
} from './helpers'

/** The app on the sample mailbox, and a way to say what Rust says in the background. */
async function listening(replace: Partial<Backend> = {}) {
  const sample = createSampleBackend()
  const { on, tell } = announcer(sample)
  const { api } = await start({
    ...sample,
    on,
    ...replace,
  })
  return { api, sample, tell }
}

/** A draft as an agent's tool leaves it in the store. */
const fromAgent = (id: number, subject: string): Draft => ({
  id,
  accountId: 'work',
  to: [{ name: 'Dana Whitlock', email: 'dana@northlight.example' }],
  cc: [],
  bcc: [],
  subject,
  body: 'Hi Dana,\n\nTomorrow is fine.\n\nSam Okafor\nOkafor Design',
  sourceMessageId: null,
  kind: 'new',
  attachments: [],
  updatedAt: Date.now(),
  writtenBy: 'Claude Code',
})

const BAR = 'Written by Claude Code. Check who it goes to and what it says before you send.'

/** The text of each row of the drafts list. A browser reads its parts with spaces between. */
const rows = () =>
  [...region('Drafts').querySelectorAll('li button')].map((row) =>
    row.textContent!.replace(/\s+/g, ' ').trim(),
  )

async function showDrafts() {
  useMail().go('drafts')
  await settle()
}

const composer = () => document.querySelector('[role=dialog][aria-label]')!

describe('a draft an agent wrote', () => {
  it('is in the list without a restart', async () => {
    const stored: Draft[] = []
    const { sample, tell } = await listening({
      drafts: async () => [...stored, ...(await sample.drafts())],
    })
    await showDrafts()
    expect(text()).not.toContain('Returns page')

    stored.push(fromAgent(950, 'Returns page'))
    await tell('drafts-changed', null)
    expect(region('Drafts').textContent).toContain('Returns page')
  })

  it('says in the list who wrote it, before the subject, and the others say nothing', async () => {
    await start()
    await showDrafts()
    expect(rows()).toHaveLength(2)
    const [own, written] = rows()
    expect(own).toMatch(/^Amara OseiPhase two, a rough range/)
    expect(written).toMatch(/^Tomas LindBy Claude CodeRe: Thursday call, new time/)
    const marks = [...region('Drafts').querySelectorAll('li button > span')].filter(
      (el) => el.textContent === 'By Claude Code',
    )
    expect(marks).toHaveLength(1)
    expect(marks[0]!.classList).toContain('text-ink-3')
  })

  it('lets the name of the agent give way to the subject in a narrow window', async () => {
    await start()
    await showDrafts()
    const [recipient, mark, subject, time] = [
      ...region('Drafts').querySelectorAll('li:nth-child(2) button > span, li:nth-child(2) time'),
    ].map((el) => [...el.classList])
    // Tests have no layout: at 390px the row was 26px wider than the list, with no subject.
    expect(recipient).toContain('shrink-0')
    expect(time).toContain('shrink-0')
    expect(mark).toContain('min-w-0')
    expect(mark).not.toContain('shrink-0')
    expect(subject).toContain('flex-[1_0_3.5rem]')
  })

  it('says in the composer who wrote it, and what to check before sending', async () => {
    await start()
    await showDrafts()
    await click(/By Claude Code/)
    const bar = [...composer().querySelectorAll('p')].find((p) => p.textContent!.trim() === BAR)!
    expect(bar).toBeTruthy()
    // Read with the composer's name when it opens, not only when someone looks for it.
    expect(composer().getAttribute('aria-describedby')).toBe(bar.id)
    // It stands between the message and Send.
    const footer = composer().querySelector('footer')!
    expect(bar.compareDocumentPosition(footer) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy()
    expect(bar.nextElementSibling).toBe(footer)
    expect(text()).toContain(
      'The original message is quoted below this reply when you send, as it arrived. Deskpost adds it. Claude Code did not write it.',
    )
  })

  it("is the person's own once opened, and is shown as it is stored", async () => {
    const sample = createSampleBackend()
    const openDraft = vi.fn(async (id: number) => ({
      ...(await sample.openDraft(id)),
      body: 'Changed since the list was read.',
    }))
    await start({ ...sample, openDraft })
    await showDrafts()
    await click(/By Claude Code/)
    const written = (await sample.drafts()).find((d) => d.writtenBy)!
    expect(openDraft.mock.calls).toEqual([[written.id]])
    expect((control('Message').element as HTMLTextAreaElement).value).toBe(
      'Changed since the list was read.',
    )
  })

  it('keeps its bar after a change, and until it is sent', async () => {
    const { api } = await start()
    await showDrafts()
    await click(/By Claude Code/)
    await control('Message').setValue('Hi Tomas,\n\n15:30 is fine.')
    await click('Save and close')
    expect((await api.drafts()).find((d) => d.writtenBy)?.body).toBe('Hi Tomas,\n\n15:30 is fine.')
    expect(rows()[0]).toMatch(/^Tomas LindBy Claude CodeRe: /)
    await click(/By Claude Code/)
    expect(text()).toContain(BAR)
    await click('Send')
    expect(text()).not.toContain(BAR)
    expect(rows().join()).not.toContain('By Claude Code')
    // Called back, it is a draft again, and still says who wrote it.
    await click('Undo')
    expect(text()).toContain(BAR)
  })

  it('shows the name of the agent as the text it is', async () => {
    const sample = createSampleBackend()
    const name = '<img src=x onerror=alert(1)> & <b>Mail</b>'
    const named = async () =>
      (await sample.drafts()).map((d) => ({ ...d, writtenBy: d.writtenBy && name }))
    await start({
      ...sample,
      drafts: named,
      openDraft: async (id) => (await named()).find((d) => d.id === id)!,
    })
    await showDrafts()
    expect(rows()[1]).toContain(`By ${name}Re:`)
    await click(/^Tomas LindBy /)
    expect(text()).toContain(`Written by ${name}. Check who it goes to`)
    expect(
      document.querySelector('[aria-label=Drafts] img, [role=dialog] img, [role=dialog] b'),
    ).toBeNull()
  })

  it('opens nothing when it is gone, and says so', async () => {
    const sample = createSampleBackend()
    await start({
      ...sample,
      openDraft: async () => {
        throw { code: 'not_found', message: 'That draft no longer exists.', retryable: false }
      },
    })
    await showDrafts()
    await click(/By Claude Code/)
    expect(useCompose().draft).toBeNull()
    expect(text()).toContain('That draft no longer exists.')
  })

  it("is no longer the agent's when discarded and brought back", async () => {
    const { api } = await start()
    await showDrafts()
    await click(/By Claude Code/)
    await click('Discard draft')
    await click('Undo')
    expect(text()).not.toContain('Written by')
    await click('Save and close')
    const drafts = await api.drafts()
    expect(drafts).toHaveLength(2)
    expect(drafts.some((d) => d.writtenBy)).toBe(false)
  })
})

describe('a draft the person wrote', () => {
  it('opens as before, with no bar and nothing asked of Rust', async () => {
    const sample = createSampleBackend()
    const openDraft = vi.fn(sample.openDraft)
    await start({ ...sample, openDraft })
    await showDrafts()
    await click(/^Amara Osei/)
    expect(openDraft).not.toHaveBeenCalled()
    expect(composer().hasAttribute('aria-describedby')).toBe(false)
    expect(text()).not.toContain('Written by')
    expect((control('Message').element as HTMLTextAreaElement).value).toMatch(/^Hi Amara,/)
  })
})

const WORK = 'sam@okafor.example'
const HOME = 'sam.okafor@postbox.example'
const HELPER = '/Applications/Deskpost.app/Contents/MacOS/deskpost-mcp'

/** Settings, Agents on the sample mailbox, with what agents did before. */
async function agentsPage(
  agent?: SampleAgent,
  replace: (sample: Backend) => Partial<Backend> = () => ({}),
) {
  const sample = createSampleBackend(Date.now(), { agent })
  const { on, tell } = announcer(sample)
  const calls = {
    allowAgents: vi.fn(sample.allowAgents),
    addAgent: vi.fn(sample.addAgent),
    pauseAgent: vi.fn(sample.pauseAgent),
    renewAgentKey: vi.fn(sample.renewAgentKey),
    removeAgent: vi.fn(sample.removeAgent),
    setAgentLevel: vi.fn(sample.setAgentLevel),
  }
  await start({
    ...sample,
    ...calls,
    on,
    ...replace(sample),
  })
  useUi().openSettings('agents')
  await settle()
  return { sample, calls, tell }
}

const page = () => document.querySelector('main')!
const pageText = () => page().textContent!.replace(/\s+/g, ' ')
const dialogText = () => dialog()!.textContent!.replace(/\s+/g, ' ')
const buttonsOf = (el: Element) =>
  [...el.querySelectorAll('button')]
    .map((b) => b.textContent!.trim())
    .filter((label) => label && label !== 'Close')
const master = () => control('Allow agents to connect')
const row = (name: string) => control(new RegExp(`^${name}`), page())
const rowText = (name: string) => row(name).element.textContent!.replace(/\s+/g, ' ').trim()
const level = (agent: string, account: string) =>
  control(`Access of ${agent} to ${account}`).element as HTMLSelectElement
const choose = async (agent: string, account: string, value: string) => {
  await control(`Access of ${agent} to ${account}`).setValue(value)
  await settle()
}
const command = () => page().querySelector('pre')?.textContent ?? ''

/**
 * The list of what agents did is asked for when it comes into view. Here nothing is in view until
 * a test says so.
 */
let watchers: (() => void)[] = []
class Watcher {
  constructor(private seen: (entries: { isIntersecting: boolean }[]) => void) {}
  observe() {
    watchers.push(() => this.seen([{ isIntersecting: true }]))
  }
  disconnect() {}
}
function nothingInView() {
  watchers = []
  vi.stubGlobal('IntersectionObserver', Watcher)
}
/** The person scrolls down to "What agents did". */
async function seeList() {
  watchers.splice(0).forEach((seen) => seen())
  await settle()
}

describe('Settings, Agents', () => {
  beforeEach(nothingInView)
  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  })

  it('comes after AI providers, and is read only when it is opened', async () => {
    await start()
    useUi().openSettings('ai')
    await settle()
    const names = [...document.querySelectorAll('nav[aria-label=Settings] li')].map((li) =>
      li.textContent!.trim(),
    )
    expect(names.slice(1, 3)).toEqual(['AI providers', 'Agents'])
    await click('Agents')
    expect(document.querySelector('h1')!.textContent).toBe('Agents')
    expect(pageText()).toContain('Agent access')
  })

  describe('agent access as a whole', () => {
    it('says so, with the reason, when the switch is on and nothing waits for agents', async () => {
      let reason: string | null = 'The folder for agents could not be made.'
      const { tell } = await agentsPage('inUse', (sample) => ({
        agentsState: async (): Promise<AgentsState> => ({
          ...(await sample.agentsState()),
          listening: false,
          notListening: reason,
        }),
      }))
      expect(master().attributes('aria-checked')).toBe('true')
      const said = [...page().querySelectorAll('p')].find((p) =>
        p.textContent!.includes('Deskpost is not waiting for agents'),
      )!
      expect(said.textContent!.replace(/\s+/g, ' ').trim()).toBe(
        'Deskpost is not waiting for agents right now, so none can connect. The folder for agents could not be made.',
      )
      expect(said.className).toContain('text-warn')
      expect(pageText()).not.toContain('Agents can connect while Deskpost is open')
      // The words follow the switch, before the list of what no agent can do.
      expect(
        said.compareDocumentPosition(master().element) & Node.DOCUMENT_POSITION_PRECEDING,
      ).toBeTruthy()

      reason = null
      await tell('agents-changed', null)
      expect(said.textContent!.trim()).toBe(
        'Deskpost is not waiting for agents right now, so none can connect.',
      )
    })

    it('says nothing of that while it waits for agents, or while the switch is off', async () => {
      await agentsPage('inUse')
      expect(pageText()).not.toContain('Deskpost is not waiting for agents')
      expect(pageText()).toContain('Agents can connect while Deskpost is open.')
    })

    it('is off at first, and says what it is and what no agent can do', async () => {
      await agentsPage()
      expect(master().attributes('aria-checked')).toBe('false')
      expect(pageText()).toContain(
        'Mail that an agent reads goes to the company behind the agent, under that company’s terms. Deskpost cannot see where it goes.',
      )
      const never = [...page().querySelectorAll('h3')].find(
        (h) => h.textContent!.trim() === 'What no agent can do',
      )!
      const lines = [...never.nextElementSibling!.querySelectorAll('li')]
      expect(lines.length).toBeGreaterThanOrEqual(8)
      expect(lines.length).toBeLessThanOrEqual(9)
      expect(lines.map((li) => li.textContent!.trim())).toContain('Send mail, or schedule it')
      expect(pageText()).toContain(
        'Deskpost also holds back sign-in mail and replaces card numbers and the like where it recognises them. It can miss some, and there is no preview.',
      )
      // Nothing can be added while nothing listens.
      expect(() => control('Add an agent')).toThrow()
      expect(pageText()).not.toContain('connections were refused')
    })

    it('asks before it is turned on, with the safe answer first', async () => {
      const { calls, sample } = await agentsPage()
      await master().trigger('click')
      await settle()
      expect(dialog()!.querySelector('h2')!.textContent).toBe(
        'Let AI agents on this computer connect to Deskpost?',
      )
      expect(dialogText()).toContain('Deskpost then waits for agents on this computer.')
      expect(dialogText()).toContain(
        'No agent can read anything until you add it and give it access to an account.',
      )
      expect(buttonsOf(dialog()!)).toEqual(['Keep it off', 'Allow agents'])

      await click('Keep it off')
      expect(dialog()).toBeNull()
      expect(calls.allowAgents).not.toHaveBeenCalled()
      expect(master().attributes('aria-checked')).toBe('false')

      await master().trigger('click')
      await settle()
      await click('Allow agents')
      expect(calls.allowAgents.mock.calls).toEqual([[true]])
      expect((await sample.agentsState()).allowed).toBe(true)
      expect(master().attributes('aria-checked')).toBe('true')
      expect(pageText()).toContain('No agents yet. Add one to choose what it may do.')
      expect(control('Add an agent')).toBeTruthy()
    })

    it('folds what no agent can do once access is on, and still says that it can miss some', async () => {
      await agentsPage('inUse')
      const fold = control('What no agent can do')
      expect(fold.attributes('aria-expanded')).toBe('false')
      expect(pageText()).not.toContain('Send mail, or schedule it')
      expect(pageText()).toContain('It can miss some, and there is no preview.')
      await fold.trigger('click')
      expect(fold.attributes('aria-expanded')).toBe('true')
      expect(document.getElementById(fold.attributes('aria-controls')!)!.textContent).toContain(
        'Send mail, or schedule it',
      )
      // Turned off, it is open again: it helps to decide.
      await fold.trigger('click')
      await master().trigger('click')
      await settle()
      expect(control('What no agent can do').attributes('aria-expanded')).toBe('true')
    })

    it('is turned off at once, and the agents keep what they had', async () => {
      const { calls } = await agentsPage('inUse')
      expect(rowText('Claude Code')).toContain('In use now')
      await master().trigger('click')
      await settle()
      expect(dialog()).toBeNull()
      expect(calls.allowAgents.mock.calls).toEqual([[false]])
      expect(master().attributes('aria-checked')).toBe('false')
      expect(rowText('Claude Code')).not.toContain('In use now')
      expect(rowText('Claude Code')).toContain('Reads 2 accounts, organises 1')
      expect(pageText()).toContain('Their access is kept while agent access is off.')
      expect(() => control('Add an agent')).toThrow()
    })

    it('says how many connections were refused, only when some were', async () => {
      await agentsPage('changed')
      expect(pageText()).toContain(
        '2 connections were refused since Deskpost started: no valid key.',
      )
      document.body.innerHTML = ''
      const one = (sample: Backend) => ({
        agentsState: async (): Promise<AgentsState> => ({
          ...(await sample.agentsState()),
          refused: 1,
        }),
      })
      await agentsPage('inUse', one)
      expect(pageText()).toContain('1 connection was refused since Deskpost started: no valid key.')
    })

    it('is one line where this package of Deskpost has none', async () => {
      await agentsPage('notOffered')
      expect(page().querySelector('section')!.textContent!.replace(/\s+/g, ' ').trim()).toBe(
        'Agent access Agent access is not available in this version of Deskpost yet. The Mac app and the .deb package for Linux have it.',
      )
      expect(page().querySelectorAll('section')).toHaveLength(1)
      expect(page().querySelectorAll('button, select, input')).toHaveLength(0)
    })

    it('says when it could not be loaded, and tries again', async () => {
      let fails = true
      await agentsPage('inUse', (sample) => ({
        agents: async () => {
          if (fails) throw { code: 'store', message: 'The mail file is busy.', retryable: true }
          return sample.agents()
        },
      }))
      expect(pageText()).toContain('Agent access could not be loaded. The mail file is busy.')
      fails = false
      await click('Try again')
      expect(rowText('Claude Code')).toContain('In use now')
    })

    it('says so when the helper is not beside the app, and offers no command', async () => {
      await agentsPage('inUse', (sample) => ({
        agentsState: async () => ({ ...(await sample.agentsState()), helper: null }),
      }))
      expect(pageText()).toContain('Deskpost cannot find its helper program')
      expect(() => control('Add an agent')).toThrow()
      await click(/^Claude Code/, page())
      expect(() => control('Make a new key')).toThrow()
    })
  })

  describe('adding an agent', () => {
    it('takes three steps, and ends with an agent that has no access', async () => {
      const { calls } = await agentsPage('inUse')
      await click('Add an agent')
      expect(document.activeElement).toBe(control('Agent').element)
      expect(
        [...control('Agent').element.querySelectorAll('option')].map((o) => o.textContent!.trim()),
      ).toEqual(['Claude Code', 'Codex', 'Cursor', 'Other'])
      expect((control('Name').element as HTMLInputElement).value).toBe('Claude Code')
      await fill('Agent', 'codex')
      expect((control('Name').element as HTMLInputElement).value).toBe('Codex')
      await click('Make the command')
      expect(calls.addAgent.mock.calls).toEqual([['Codex']])
      expect(command()).toMatch(
        new RegExp(
          `^codex mcp add deskpost --env DESKPOST_AGENT_KEY=${AGENT.keyBegins}[0-9a-f]{${AGENT.keyDigits}} -- ${HELPER}$`,
        ),
      )
      expect(pageText()).toContain('Deskpost shows it only once')
      expect(pageText()).toContain('in the terminal’s history')
      expect(pageText()).toContain('If you move Deskpost, make a new key.')
      // The sample agent answers at once.
      expect(page().querySelector('[role=status]')!.textContent).toContain(
        'The agent reached Deskpost',
      )
      expect(rowText('Codex')).toContain('No access to any account')

      await click('Done')
      expect(pageText()).not.toContain(AGENT.keyBegins)
      expect(row('Codex').attributes('aria-expanded')).toBe('true')
      expect(document.activeElement).toBe(row('Codex').element)
      expect(level('Codex', WORK).value).toBe('none')
      expect(level('Codex', HOME).value).toBe('none')
    })

    it('gives Claude Code a command for all its projects', async () => {
      await agentsPage('noContact')
      await click('Add an agent')
      await click('Make the command')
      expect(command()).toMatch(
        new RegExp(
          `^claude mcp add --env DESKPOST_AGENT_KEY=${AGENT.keyBegins}[0-9a-f]+ --scope user deskpost -- ${HELPER}$`,
        ),
      )
    })

    it.each([
      ['cursor', 'Cursor', '.cursor/mcp.json'],
      ['other', 'My agent', 'where your agent keeps its MCP servers'],
    ])('gives %s a block for its settings file', async (kind, name, where) => {
      await agentsPage('noContact')
      await click('Add an agent')
      await fill('Agent', kind)
      if (kind === 'other') {
        expect((control('Name').element as HTMLInputElement).value).toBe('')
        await fill('Name', name)
      }
      await click('Make the command')
      const block = JSON.parse(command()) as {
        mcpServers: { deskpost: { command: string; env: Record<string, string> } }
      }
      expect(block.mcpServers.deskpost.command).toBe(HELPER)
      expect(block.mcpServers.deskpost.env.DESKPOST_AGENT_KEY).toMatch(/^deskpost_agent_/)
      expect(pageText()).toContain(where)
      expect(rowText(name)).toContain('Never used')
    })

    it('quotes a path that a shell would split', async () => {
      await agentsPage('noContact', (sample) => ({
        agentsState: async () => ({
          ...(await sample.agentsState()),
          helper: "/Users/sam/My Apps/Sam's/deskpost-mcp",
        }),
      }))
      await click('Add an agent')
      await click('Make the command')
      expect(command()).toMatch(/ -- '\/Users\/sam\/My Apps\/Sam'\\''s\/deskpost-mcp'$/)
    })

    it('copies the command, and says so', async () => {
      const writeText = vi.fn(async () => {})
      vi.stubGlobal('navigator', { ...navigator, clipboard: { writeText } })
      await agentsPage('noContact')
      await click('Add an agent')
      await click('Make the command')
      await click('Copy')
      expect(writeText.mock.calls).toEqual([[command()]])
      expect(text()).toContain('Copied')
      writeText.mockRejectedValueOnce(new Error('denied'))
      await click('Copy')
      expect(text()).toContain('The command could not be copied. Select it and copy it instead.')
      vi.unstubAllGlobals()
    })

    it('says what is wrong with a name, in the place where it is typed', async () => {
      const { calls } = await agentsPage('inUse')
      await click('Add an agent')
      await click('Make the command')
      const name = control('Name')
      expect(name.attributes('aria-invalid')).toBe('true')
      const problem = document.getElementById(name.attributes('aria-describedby')!)!
      expect(problem.textContent).toContain(AGENT.errors.nameTaken.message)
      expect(document.activeElement).toBe(name.element)
      expect(command()).toBe('')

      await fill('Name', 'Claude Code at work')
      await click('Make the command')
      expect(calls.addAgent).toHaveBeenLastCalledWith('Claude Code at work')
      expect(command()).toContain('claude mcp add')
    })

    it('can be left before anything is made, and the focus goes back', async () => {
      const { calls } = await agentsPage('inUse')
      await click('Add an agent')
      await click('Cancel')
      expect(calls.addAgent).not.toHaveBeenCalled()
      expect(() => control('Make the command')).toThrow()
      expect(document.activeElement).toBe(control('Add an agent').element)
    })

    it('waits in words, and after 2 minutes says what to try', async () => {
      await agentsPage('noContact')
      await click('Add an agent')
      vi.useFakeTimers()
      await control('Make the command').trigger('click')
      await vi.advanceTimersByTimeAsync(1000)
      await flushPromises()
      const status = () => page().querySelector('[role=status]')!.textContent!.replace(/\s+/g, ' ')
      expect(status()).toContain('Waiting for the agent')
      expect(status()).not.toContain('Nothing from Claude Code yet')
      await vi.advanceTimersByTimeAsync(2 * 60_000)
      await flushPromises()
      expect(status()).toContain('Waiting for the agent')
      expect(status()).toContain(
        'Nothing from Claude Code yet. Check that the command ran without an error, then start Claude Code again and ask it about your mail.',
      )
      vi.useRealTimers()
      // Closed while it waits, the agent is in the list and says how to finish.
      await click('Close')
      expect(rowText('Claude Code')).toContain('Never used')
      expect(pageText()).toContain(
        'To finish, run its command in a terminal, or put its settings block in the agent’s settings file',
      )
    })

    it('hears of the first contact from the app', async () => {
      const { tell, sample } = await agentsPage('noContact')
      await click('Add an agent')
      await click('Make the command')
      expect(page().querySelector('[role=status]')!.textContent).toContain('Waiting for the agent')
      const { id } = (await sample.agents())[0]!
      await tell('agent-contact', id)
      expect(page().querySelector('[role=status]')!.textContent).toContain(
        'The agent reached Deskpost',
      )
      expect(pageText()).toContain('It has no access to any account yet.')
    })

    it('is where it was left when the person comes back to Settings', async () => {
      await agentsPage('noContact')
      await click('Add an agent')
      await click('Make the command')
      useUi().screen = 'mail'
      await settle()
      useUi().openSettings('agents')
      await settle()
      // The key was shown once. The agent waits in the list.
      expect(text()).not.toContain(AGENT.keyBegins)
      expect(rowText('Claude Code')).toContain('Never used')
      await click(/^Claude Code/, page())
      expect(pageText()).toContain(
        'To finish, run its command in a terminal, or put its settings block in the agent’s settings file. If you no longer have it, make a new key.',
      )
    })
  })

  describe('the list of agents', () => {
    it('says for each closed row how many accounts it reads, organises and drafts in', async () => {
      await agentsPage('changed')
      expect(rowText('Claude Code')).toContain('Reads 2 accounts, organises 2, drafts in 1')
      expect(rowText('Codex')).toContain('Reads 1 account')
      expect(rowText('Codex')).not.toContain('organises')
      expect(page().querySelectorAll('[aria-expanded=true]')).toHaveLength(0)
    })

    it('says when each was used', async () => {
      await agentsPage('changed')
      expect(rowText('Claude Code')).toContain('Last used 2 minutes ago')
      expect(rowText('Codex')).toContain('Last used 5 hours ago')
      document.body.innerHTML = ''
      await agentsPage('neverUsed')
      expect(rowText('Claude Code')).toMatch(/Reads 1 account ?Never used$/)
    })

    it('says in warning ink, and with the time, that the limit holds changes back', async () => {
      await agentsPage('paused')
      expect(rowText('Claude Code')).toMatch(/Changes limited until \d\d?:\d\d/)
      const value = row('Claude Code').element.querySelector('.text-warn')!
      expect(value.textContent).toContain('Changes limited until')
      expect(value.querySelector('time')!.getAttribute('datetime')).toMatch(/^\d{4}-\d\d-\d\dT/)

      await click(/^Claude Code/, page())
      const { changes, minutes } = AGENT.limits
      expect(pageText()).toMatch(
        new RegExp(
          `Changes limited until \\d\\d?:\\d\\d(\\s[AP]M|\\s[ap]\\.m)?\\. It changed more than ${changes - 50} conversations in ${minutes} minutes, close to the limit of ${changes}\\. It can still read\\. Review what it did below\\.`,
        ),
      )
    })

    it('ends the sentence once where the time itself ends in a stop', async () => {
      const time = vi.spyOn(Date.prototype, 'toLocaleTimeString').mockReturnValue('5:50 p.m.')
      onTestFinished(() => time.mockRestore())
      await agentsPage('paused')
      await click(/^Claude Code/, page())
      expect(pageText()).toContain('Changes limited until 5:50 p.m. It changed more than')
    })

    it('lets go of the pause when its time has come, without being asked', async () => {
      // Only the clock and what repeats: the page itself still loads as it does.
      vi.useFakeTimers({ now: Date.now(), toFake: ['setInterval', 'clearInterval', 'Date'] })
      await agentsPage('paused')
      expect(rowText('Claude Code')).toContain('Changes limited until')
      await vi.advanceTimersByTimeAsync(8 * 60_000)
      await settle()
      expect(rowText('Claude Code')).not.toContain('Changes limited')
      expect(rowText('Claude Code')).toContain('In use now')
    })

    it('says that changes are stopped until the person has looked', async () => {
      await agentsPage('review')
      expect(row('Claude Code').element.querySelector('.text-warn')!.textContent).toBe(
        'Changes limited until you review',
      )
      await click(/^Claude Code/, page())
      const most = AGENT.limits.changesBeforeReview
      expect(pageText()).toContain(
        `Changes limited until you review. It changed more than ${(most - 50).toLocaleString()} conversations since you last opened the list below, close to the limit of ${most.toLocaleString()}. It can still read.`,
      )
    })

    it('says that all of its work is stopped while more is new than the list keeps', async () => {
      await agentsPage('changed', (sample) => ({
        agents: async () =>
          (await sample.agents()).map((agent) => ({
            ...agent,
            workStopped: true,
            changesStopped: { type: 'review' as const },
          })),
      }))
      expect(row('Claude Code').element.querySelector('.text-warn')!.textContent).toBe(
        'Stopped until you review',
      )
      await click(/^Claude Code/, page())
      expect(pageText()).toContain(
        `Stopped until you review. More than ${AGENT.limits.listed.toLocaleString()} entries are new since you last opened the list below. Until you open it, no agent can search, read, change or draft.`,
      )
      expect(pageText()).not.toContain('It can still read')
    })

    it('opens one row at a time, in place', async () => {
      await agentsPage('changed')
      await click(/^Claude Code/, page())
      expect(row('Claude Code').attributes('aria-expanded')).toBe('true')
      await click(/^Codex/, page())
      expect(row('Claude Code').attributes('aria-expanded')).toBe('false')
      expect(row('Codex').attributes('aria-expanded')).toBe('true')
      await click(/^Codex/, page())
      expect(page().querySelectorAll('[aria-expanded=true]')).toHaveLength(0)
    })

    it('follows what the app says of its agents', async () => {
      const { sample, tell } = await agentsPage('inUse')
      const { id } = (await sample.agents())[0]!
      await sample.pauseAgent(id, true)
      await tell('agents-changed', null)
      expect(rowText('Claude Code')).toContain('Paused by you')
      await sample.pauseAgent(id, false)
      await tell('agent-activity', null)
      expect(rowText('Claude Code')).not.toContain('Paused by you')
    })

    it('keeps the newest answer when the app answers in another order', async () => {
      // Each answer is what held when it was asked for, and waits until the test lets it go.
      const waiting: (() => void)[] = []
      let held = false
      const { sample, tell } = await agentsPage('inUse', (sample) => ({
        agents: async () => {
          const answer = await sample.agents()
          if (held) await new Promise<void>((letGo) => waiting.push(letGo))
          return answer
        },
      }))
      const { id } = (await sample.agents())[0]!
      held = true
      // The agent's last call, and a moment later the person's pause: two questions, or one
      // that waits for the other.
      await tell('agent-activity', null)
      await sample.pauseAgent(id, true)
      await tell('agents-changed', null)
      expect(rowText('Claude Code')).not.toContain('Paused by you')
      // The later question is answered first.
      while (waiting.length) {
        waiting.pop()!()
        await settle()
      }
      expect(rowText('Claude Code')).toContain('Paused by you')
    })

    it('asks once more, not once for each call, while an agent is at work', async () => {
      const waiting: (() => void)[] = []
      const asked = vi.fn()
      let held = false
      const { sample, tell } = await agentsPage('inUse', (sample) => ({
        agents: async () => {
          asked()
          const answer = await sample.agents()
          if (held) await new Promise<void>((letGo) => waiting.push(letGo))
          return answer
        },
      }))
      const { id } = (await sample.agents())[0]!
      asked.mockClear()
      held = true
      for (let call = 0; call < 20; call++) await tell('agent-activity', null)
      expect(asked).toHaveBeenCalledTimes(1)
      await sample.pauseAgent(id, true)
      await tell('agent-activity', null)
      while (waiting.length) {
        waiting.shift()!()
        await settle()
      }
      // One more, for all that happened meanwhile, and it says what holds now.
      expect(asked).toHaveBeenCalledTimes(2)
      expect(rowText('Claude Code')).toContain('Paused by you')
    })

    it('gives every control a name of its own', async () => {
      await agentsPage('changed')
      await click(/^Claude Code/, page())
      const names = [...page().querySelectorAll('button, select, input')].map((el) =>
        (el.getAttribute('aria-label') ?? el.textContent!).replace(/\s+/g, ' ').trim(),
      )
      expect(names.every(Boolean)).toBe(true)
      expect(new Set(names).size).toBe(names.length)
    })
  })

  describe('an open agent', () => {
    it('is paused by its switch, at once, and keeps its access', async () => {
      const { calls, sample } = await agentsPage('inUse')
      await click(/^Claude Code/, page())
      const allow = () => control('Allow Claude Code')
      expect(allow().attributes('aria-checked')).toBe('true')
      await allow().trigger('click')
      await settle()
      const { id } = (await sample.agents())[0]!
      expect(calls.pauseAgent.mock.calls).toEqual([[id, true]])
      expect(dialog()).toBeNull()
      expect(allow().attributes('aria-checked')).toBe('false')
      // Third ink: the person did this, so it needs no second look.
      const value = [...row('Claude Code').element.querySelectorAll('span')].find(
        (span) => span.textContent === 'Paused by you',
      )!
      expect(value.classList).toContain('text-ink-3')
      expect(rowText('Claude Code')).toContain('Paused by you')
      expect(rowText('Claude Code')).toContain('Reads 2 accounts, organises 1')
      expect(level('Claude Code', WORK).value).toBe('organise')

      await allow().trigger('click')
      await settle()
      expect(calls.pauseAgent).toHaveBeenLastCalledWith(id, false)
      expect(rowText('Claude Code')).not.toContain('Paused by you')
    })

    it('has one field for each account, with four levels and what the level means', async () => {
      await agentsPage('inUse')
      await click(/^Claude Code/, page())
      const work = level('Claude Code', WORK)
      expect([...work.options].map((o) => o.textContent!.trim())).toEqual([
        'No access',
        'Read',
        'Read and organise',
        'Read, organise and draft',
      ])
      expect(work.value).toBe('organise')
      expect(level('Claude Code', HOME).value).toBe('read')
      const address = [...page().querySelectorAll('p')].find((p) => p.textContent === WORK)!
      expect(address.title).toBe(WORK)
      expect(address.classList).toContain('truncate')
      expect(address.parentElement!.textContent).toContain(
        'Can search, read and organise mail here. Cannot write drafts.',
      )
    })

    it('changes between levels at once where the person agreed before', async () => {
      const { calls, sample } = await agentsPage('inUse')
      await click(/^Claude Code/, page())
      const { id } = (await sample.agents())[0]!
      await choose('Claude Code', WORK, 'draft')
      expect(dialog()).toBeNull()
      expect(calls.setAgentLevel.mock.calls).toEqual([[id, 'work', 'draft', false]])
      expect(rowText('Claude Code')).toContain('Reads 2 accounts, organises 1, drafts in 1')
      await choose('Claude Code', WORK, 'none')
      expect(dialog()).toBeNull()
      expect(rowText('Claude Code')).toContain('Reads 1 account')
      // Back up again: the person has agreed to this account for this agent.
      await choose('Claude Code', WORK, 'read')
      expect(dialog()).toBeNull()
      expect(level('Claude Code', WORK).value).toBe('read')
      expect(calls.setAgentLevel).toHaveBeenCalledTimes(3)
    })

    it('asks before the first access to an account, and gives none without a yes', async () => {
      const { calls, sample } = await agentsPage('neverUsed')
      await click(/^Claude Code/, page())
      expect(level('Claude Code', HOME).value).toBe('none')
      await choose('Claude Code', HOME, 'organise')
      expect(dialog()!.querySelector('h2')!.textContent).toBe(
        `Let Claude Code read mail in ${HOME}?`,
      )
      expect(dialogText()).toContain(
        'goes to the company behind the agent, under that company’s terms',
      )
      expect(dialogText()).toContain('Deskpost cannot see where it goes and shows no preview.')
      expect(dialogText()).toContain(
        'Deskpost holds back sign-in mail it recognises, and can miss some.',
      )
      expect(dialogText()).toContain('It may include other people’s information.')
      expect(dialogText()).toContain('Read and organise')
      expect(buttonsOf(dialog()!)).toEqual(['Keep it off', 'Allow in this account'])

      await click('Keep it off')
      expect(calls.setAgentLevel).not.toHaveBeenCalled()
      expect(level('Claude Code', HOME).value).toBe('none')
      expect((await sample.agents())[0]!.access).toEqual([{ accountId: 'work', level: 'read' }])

      await choose('Claude Code', HOME, 'organise')
      await click('Allow in this account')
      const { id } = (await sample.agents())[0]!
      expect(calls.setAgentLevel.mock.calls).toEqual([[id, 'home', 'organise', true]])
      expect(dialog()).toBeNull()
      expect(level('Claude Code', HOME).value).toBe('organise')
      expect(rowText('Claude Code')).toContain('Reads 2 accounts, organises 1')
    })

    it('never asks the app for a first access without the yes', async () => {
      // The app refuses it too. This holds the window to asking first.
      const { calls } = await agentsPage('neverUsed')
      await click(/^Claude Code/, page())
      for (const value of ['read', 'organise', 'draft']) {
        await choose('Claude Code', HOME, value)
        await click('Keep it off')
      }
      expect(calls.setAgentLevel).not.toHaveBeenCalled()
    })

    it('shows an account that was added later with no access', async () => {
      await agentsPage('inUse')
      const mail = useMail()
      const later: Account = { ...mail.accounts[0]!, id: 'later', email: 'sam@later.example' }
      mail.accounts = [...mail.accounts, later]
      await click(/^Claude Code/, page())
      expect(level('Claude Code', 'sam@later.example').value).toBe('none')
      expect(rowText('Claude Code')).toContain('Reads 2 accounts, organises 1')
    })

    it('says what to do when there is no account', async () => {
      await agentsPage('noContact')
      await click('Add an agent')
      await click('Make the command')
      await click('Close')
      useMail().accounts = []
      await settle()
      expect(pageText()).toContain('Add an email account to choose what an agent may do.')
      expect(page().querySelectorAll('select')).toHaveLength(0)
    })

    it('says so when a level could not be saved, and shows what holds', async () => {
      await agentsPage('inUse', () => ({
        setAgentLevel: async () => {
          throw AGENT.errors.noAccount
        },
      }))
      await click(/^Claude Code/, page())
      await choose('Claude Code', WORK, 'draft')
      expect(text()).toContain(AGENT.errors.noAccount.message)
      expect(level('Claude Code', WORK).value).toBe('organise')
    })

    it('makes a new key after asking, and shows the new command until the row closes', async () => {
      const { calls, sample } = await agentsPage('inUse')
      await click(/^Claude Code/, page())
      await click('Make a new key')
      expect(dialog()!.querySelector('h2')!.textContent).toBe('Make a new key for Claude Code?')
      expect(dialogText()).toContain(
        'Claude Code stops working until you run the new command in a terminal, or put the new settings block in its settings file. Its access stays as it is.',
      )
      expect(buttonsOf(dialog()!)).toEqual(['Keep the key', 'Make a new key'])
      await click('Keep the key')
      expect(calls.renewAgentKey).not.toHaveBeenCalled()

      await click('Make a new key')
      await click('Make a new key', dialog()!)
      const { id } = (await sample.agents())[0]!
      expect(calls.renewAgentKey.mock.calls).toEqual([[id]])
      expect(dialog()).toBeNull()
      expect(command()).toMatch(/^claude mcp add --env DESKPOST_AGENT_KEY=deskpost_agent_/)
      // A screen reader reads the heading of what is new, as after adding an agent.
      expect(document.activeElement!.tagName).toBe('H3')
      expect(document.activeElement!.textContent!.trim()).toBe('The new command')
      // The name says which agent it is, and the person can say otherwise.
      await fill('Show the command for', 'codex')
      expect(command()).toMatch(/^codex mcp add deskpost /)

      await click(/^Claude Code/, page())
      await click(/^Claude Code/, page())
      expect(command()).toBe('')
      expect(text()).not.toContain(AGENT.keyBegins)
    })

    it('is removed after asking, with the safe answer first', async () => {
      const { calls, sample } = await agentsPage('changed')
      await click(/^Codex/, page())
      await click('Remove agent')
      expect(dialog()!.querySelector('h2')!.textContent).toBe('Remove this agent?')
      expect(dialogText()).toContain(
        'Codex can no longer connect, and its access to your accounts ends. Nothing it did is undone, and its drafts stay.',
      )
      expect(buttonsOf(dialog()!)).toEqual(['Keep agent', 'Remove agent'])
      await click('Keep agent')
      expect(calls.removeAgent).not.toHaveBeenCalled()

      const codex = (await sample.agents()).find((agent) => agent.name === 'Codex')!
      await click('Remove agent')
      await click('Remove agent', dialog()!)
      expect(calls.removeAgent.mock.calls).toEqual([[codex.id]])
      expect(dialog()).toBeNull()
      expect(() => row('Codex')).toThrow()
      expect(rowText('Claude Code')).toContain('Reads 2 accounts')
      expect(document.activeElement).toBe(control('Add an agent').element)
    })

    it('stays with its removal until it is done', async () => {
      let remove = held<[number], void>(async () => {})
      await agentsPage('changed', (sample) => {
        remove = held(sample.removeAgent)
        return { removeAgent: remove.call }
      })
      await click(/^Codex/, page())
      await click('Remove agent')
      await click('Remove agent', dialog()!)
      await click('Keep agent')
      await leave(dialog()!)
      expect(dialog()!.getAttribute('closedby')).toBe('none')
      await remove.go()
      expect(dialog()).toBeNull()
      expect(() => row('Codex')).toThrow()
    })

    it('can be kept while a change to its access still runs', async () => {
      let pause = held<[number, boolean], void>(async () => {})
      await agentsPage('changed', (sample) => {
        pause = held(sample.pauseAgent)
        return { pauseAgent: pause.call }
      })
      await click(/^Codex/, page())
      await click('Allow Codex')
      expect(pause.call).toHaveBeenCalledTimes(1)
      await click('Remove agent')
      await leave(dialog()!)
      expect(dialog()).toBeNull()
      await pause.go()
    })

    it('shows the name of an agent as the text it is', async () => {
      const name = '<img src=x onerror=alert(1)> <b>bot</b>'
      await agentsPage('noContact')
      await click('Add an agent')
      await fill('Name', name)
      await click('Make the command')
      await click('Close')
      expect(pageText()).toContain(`Allow ${name}`)
      expect(page().querySelector('img, b')).toBeNull()
    })
  })
})

const log = () =>
  [...page().querySelectorAll('section')].find(
    (section) => section.querySelector('h2')?.textContent?.trim() === 'What agents did',
  )!
const logText = () => log().textContent!.replace(/\s+/g, ' ')
const entries = () => [...log().querySelectorAll('li[data-call]')]
const opener = (entry: Element) => entry.querySelector('button')!
/** What a row says: its first line, its second, and what stands for Undo. */
const lines = (entry: Element) =>
  [...opener(entry).querySelectorAll(':scope > span > span')].map((line) => line.textContent!)
const firstLines = () => entries().map((entry) => lines(entry)[0]!)
const entryOf = (words: string | RegExp) => {
  const found = entries().find((entry) =>
    typeof words === 'string' ? lines(entry)[0] === words : words.test(lines(entry)[0]!),
  )
  if (!found) throw new Error(`No entry that says ${words}`)
  return found
}
/** A browser takes the focus from a button that stops taking input. jsdom leaves it there. */
const loseFocus = () => (document.activeElement as HTMLElement | null)?.blur()
const undoOf = (entry: Element) =>
  [...entry.querySelectorAll('button')].find((b) => b.textContent!.trim() === 'Undo')
async function openEntry(words: string | RegExp) {
  const entry = entryOf(words)
  opener(entry).click()
  await settle()
  return entry
}

/** Settings, Agents with the list in view. */
async function listPage(
  agent?: SampleAgent,
  replace: (sample: Backend) => Partial<Backend> = () => ({}),
) {
  const on = await agentsPage(agent, replace)
  await seeList()
  return on
}

const entry = (set: Partial<AgentLogEntry>): AgentLogEntry => ({
  id: 1,
  call: 1,
  at: Date.now() - 60_000,
  agentId: 1,
  agentName: 'Claude Code',
  accountId: 'work',
  tool: 'read',
  threads: [{ threadId: 2, subject: 'Invoice 2041 is due Friday' }],
  query: null,
  filters: null,
  returned: 1,
  replaced: 0,
  change: null,
  undoToken: null,
  undone: null,
  refusal: null,
  times: 1,
  ...set,
})

describe('Settings, Agents, what agents did', () => {
  beforeEach(nothingInView)
  afterEach(() => {
    vi.useRealTimers()
    vi.unstubAllGlobals()
  })

  it('is asked for when it comes into view', async () => {
    const agentLog = vi.fn()
    await agentsPage('changed', (sample) => ({
      agentLog: (before) => (agentLog(before), sample.agentLog(before)),
    }))
    expect(logText()).toContain('What agents did')
    expect(entries()).toHaveLength(0)
    expect(control('Show the list', log())).toBeDefined()
    expect(logText()).not.toContain('Nothing is listed')
    expect(agentLog).not.toHaveBeenCalled()

    await seeList()
    expect(agentLog).toHaveBeenCalledWith(null)
    expect(entries().length).toBeGreaterThan(10)
  })

  it('waits to be asked for while changes are stopped until the person reviews', async () => {
    const agentLog = vi.fn()
    await agentsPage('review', (sample) => ({
      agentLog: (before) => (agentLog(before), sample.agentLog(before)),
    }))
    expect(rowText('Claude Code')).toContain('Changes limited until you review')
    // In view from the start, as in a tall window: that is not yet a look at the list.
    await seeList()
    // Nor is the Tab key passing over the button.
    const show = control('Show the list', log())
    ;(show.element as HTMLElement).focus()
    await settle()
    expect(agentLog).not.toHaveBeenCalled()
    expect(entries()).toHaveLength(0)
    expect(rowText('Claude Code')).toContain('Changes limited until you review')

    await show.trigger('click')
    await settle()
    expect(agentLog).toHaveBeenCalledWith(null)
    expect(entries().length).toBeGreaterThan(10)
    expect(rowText('Claude Code')).not.toContain('Changes limited')
    expect(document.activeElement).toBe(log().querySelector('h2'))
  })

  it('does not ask by itself either where the window cannot say what is in view', async () => {
    vi.stubGlobal('IntersectionObserver', undefined)
    const agentLog = vi.fn()
    await agentsPage('review', (sample) => ({
      agentLog: (before) => (agentLog(before), sample.agentLog(before)),
    }))
    expect(agentLog).not.toHaveBeenCalled()
    expect(control('Show the list', log())).toBeDefined()
  })

  it('is reached by Tab too: a button stands for it, and the focus goes to the heading', async () => {
    await agentsPage('changed')
    const show = control('Show the list', log())
    ;(show.element as HTMLElement).focus()
    await settle()
    expect(entries().length).toBeGreaterThan(10)
    expect(() => control('Show the list', log())).toThrow()
    expect(document.activeElement).toBe(log().querySelector('h2'))
  })

  it('says what is listed, where it is kept and how far Undo goes', async () => {
    await listPage('changed')
    expect(UNDO_HOURS).toBe(AGENT.limits.undoHours)
    expect(LISTED).toBe(AGENT.limits.listed)
    expect(logText()).toContain(
      'Every search, read, change and draft of an agent, and most calls that Deskpost refused it. The list is stored only on this computer. A change can be undone for 24 hours, as far as the mail has not changed since.',
    )
    // What few people need waits behind a line that names it.
    expect(logText()).not.toContain('Some refused calls leave no entry')
    await click('About this list', log())
    expect(logText()).toContain(
      'Some refused calls leave no entry: one from a paused agent, one with a wrong key, and one that asks for its accounts or categories. The list keeps about 10,000 entries, and older ones drop out.',
    )
  })

  it('says in words what happened, newest first', async () => {
    await listPage('changed')
    expect(firstLines().slice(0, 16)).toEqual([
      'Read ‘Contract redline, clause 7’',
      'Read ‘Invoice 2041 is due Friday’',
      'Searched for ‘invoice’',
      'Took back its change to 1 conversation',
      'Moved 1 conversation to Trash',
      'Archived 2 conversations',
      'Archived 2 conversations',
      'Marked 3 conversations as read',
      `Refused 4 times: draft in ${WORK}`,
      'Wrote a draft in ‘Thursday call, new time’',
      'Read ‘Thursday call, new time’',
      'Added 1 conversation to Favourites',
      'Put 1 conversation in ‘Clients’',
      'Read ‘Maintenance on Sunday, 02:00 to 03:00 UTC’',
      'Archived 1 conversation',
      'Searched for ‘receipt’',
    ])
    const read = entries()[0]!
    expect(lines(read)[0]).toBe('Read ‘Contract redline, clause 7’')
    expect(opener(read).querySelector('.font-medium')!.textContent).toBe(lines(read)[0])
    expect(lines(read)[1]).toMatch(new RegExp(`^Claude Code, ${WORK}(, \\d+ details? replaced)?$`))
    const time = opener(read).querySelector('time')!
    expect(time.getAttribute('datetime')).toMatch(/^\d{4}-\d\d-\d\dT/)
    expect(time.textContent).toMatch(/\d\d?:\d\d/)
    // A refusal names its account in the first line, so the second has the agent alone.
    expect(lines(entryOf(/^Refused/))).toEqual([`Refused 4 times: draft in ${WORK}`, 'Codex'])
  })

  it('says how many details were replaced, where some were', async () => {
    await listPage('changed', () => ({
      agentLog: async () => [
        entry({ id: 2, call: 2, threads: [{ threadId: 2, subject: 'Card' }], replaced: 3 }),
        entry({ id: 1, call: 1, replaced: 1 }),
      ],
    }))
    expect(lines(entries()[0]!)).toEqual([
      'Read ‘Card’',
      `Claude Code, ${WORK}, 3 details replaced`,
    ])
    expect(lines(entries()[1]!)[1]).toBe(`Claude Code, ${WORK}, 1 detail replaced`)
  })

  it('shows a call in two accounts as one row, with one Undo for all of it', async () => {
    await listPage('changed')
    const both = entries().filter(
      (row) => lines(row)[1] === `Claude Code, ${HOME}, ${WORK}` && undoOf(row),
    )
    expect(both).toHaveLength(1)
    expect(lines(both[0]!)[0]).toBe('Archived 2 conversations')
    opener(both[0]!).click()
    await settle()
    expect(both[0]!.textContent).toContain(
      'This was one change in 2 accounts. Undo takes back all of it.',
    )
    // The search looked in both accounts too.
    expect(lines(entryOf('Searched for ‘invoice’'))[1]).toBe(`Claude Code, ${WORK}, ${HOME}`)
  })

  it('says truthfully that a read or a search was not finished', async () => {
    await listPage('changed', () => ({
      agentLog: async () => [
        entry({ id: 3, call: 3, returned: null, replaced: null }),
        entry({ id: 2, call: 2, tool: 'search', query: 'invoice', threads: [], returned: null }),
      ],
    }))
    expect(lines(entries()[0]!)).toEqual([
      'Asked to read ‘Invoice 2041 is due Friday’',
      `Claude Code, ${WORK}, not finished, nothing was handed over`,
    ])
    expect(lines(entries()[1]!)[0]).toBe('Asked to search for ‘invoice’')
    const read = await openEntry(/^Asked to read/)
    expect(read.textContent).toContain('The answer never left Deskpost. Nothing was handed over.')
    expect(read.textContent).not.toContain('Show what was handed over')
    // Nothing was handed over, so no subject leads anywhere either.
    expect(read.querySelectorAll('button')).toHaveLength(1)
  })

  it('opens one row at a time, in place, and lists the conversations by subject', async () => {
    await listPage('changed')
    const marked = await openEntry('Marked 3 conversations as read')
    expect(opener(marked).getAttribute('aria-expanded')).toBe('true')
    const panel = document.getElementById(opener(marked).getAttribute('aria-controls')!)!
    expect([...panel.querySelectorAll('li button')].map((b) => b.textContent!.trim())).toEqual([
      'Invoice 2041 is due Friday',
      'Draft proposal v3',
      'Could you quote for a second phase?',
    ])
    await openEntry('Put 1 conversation in ‘Clients’')
    expect(opener(marked).getAttribute('aria-expanded')).toBe('false')
    expect(log().querySelectorAll('[aria-expanded=true]')).toHaveLength(1)
    await openEntry('Put 1 conversation in ‘Clients’')
    expect(log().querySelectorAll('[aria-expanded=true]')).toHaveLength(0)
  })

  it('opens a conversation in the mail view from its subject', async () => {
    await listPage('changed')
    const marked = await openEntry('Marked 3 conversations as read')
    await click('Draft proposal v3', marked)
    expect(useUi().screen).toBe('mail')
    expect(useMail().detail?.summary.subject).toBe('Draft proposal v3')
    // The page that had the focus is gone: the mail takes it, as after any control that goes.
    expect(document.activeElement).not.toBe(document.body)
    expect(document.activeElement!.closest('#conversations, main')).not.toBeNull()
  })

  it('opens it where it can be seen, also when Drafts was left for Settings', async () => {
    await listPage('changed')
    useMail().go('drafts')
    useUi().openSettings('agents')
    await settle()
    const marked = await openEntry('Marked 3 conversations as read')
    await click('Draft proposal v3', marked)
    expect(region('Reading pane').textContent).toContain('Draft proposal v3')
  })

  it('ends a selection that would keep the list in front of it, and only then', async () => {
    await listPage('changed')
    const { threads } = useMail()
    const shown = () => (region('Reading pane') as HTMLElement).style.display !== 'none'
    for (const [readingPane, selected] of [
      ['right', 1],
      ['hidden', 0],
    ] as const) {
      await useSettings().update({ readingPane })
      useMail().checked = new Set([threads[0]!.id])
      useUi().openSettings('agents')
      await settle()
      await seeList()
      const marked = await openEntry('Marked 3 conversations as read')
      await click('Draft proposal v3', marked)
      expect(useMail().checked.size).toBe(selected)
      expect(shown()).toBe(true)
      expect(region('Reading pane').textContent).toContain('Draft proposal v3')
    }
  })

  it('shows what a read handed over, when asked, built again', async () => {
    const handedOver = vi.fn()
    await listPage('changed', (sample) => ({
      agentHandedOver: (id) => (handedOver(id), sample.agentHandedOver(id)),
    }))
    const read = await openEntry('Read ‘Invoice 2041 is due Friday’')
    expect(handedOver).not.toHaveBeenCalled()
    expect(read.querySelector('[aria-label="What was handed over"]')).toBeNull()
    await click('Show what was handed over', read)
    expect(handedOver).toHaveBeenCalledTimes(1)
    const shown = read.querySelector('[aria-label="What was handed over"]')!
    const handed = AGENT.mail[1]!
    expect(shown.getAttribute('tabindex')).toBe('0')
    expect(shown.classList).toContain('selectable')
    expect(shown.textContent).toContain(handed.messages[0]!.text.slice(0, 40))
    expect(shown.textContent).toContain(`From: `)
    expect(shown.textContent).toContain(handed.messages[0]!.from.email)
    expect(shown.textContent).toMatch(/\d+ details? replaced/)
    expect(read.textContent).toContain(
      `The agent was given ${handed.messages.length === 1 ? '1 message' : `${handed.messages.length} messages`} in this call. This is the whole conversation as it is now, with recognised details replaced. It can include messages the agent did not get.`,
    )
    // The button stays and puts it away again, so the focus keeps its place.
    const hide = control('Hide what was handed over', read)
    expect(hide.attributes('aria-expanded')).toBe('true')
    await hide.trigger('click')
    expect(read.querySelector('[aria-label="What was handed over"]')).toBeNull()
    await click('Show what was handed over', read)
    expect(handedOver).toHaveBeenCalledTimes(2)
    // A closed row forgets it.
    opener(read).click()
    await settle()
    opener(read).click()
    await settle()
    expect(read.querySelector('[aria-label="What was handed over"]')).toBeNull()
  })

  it('says how much of a long conversation the agent was given in the call', async () => {
    const handed = AGENT.mail[1]!
    const answer = (given: number, now: number) => ({
      ...handed,
      category: null,
      reason: null,
      messages: handed.messages.map((message) => ({ ...message, date: Date.now() })),
      given,
      now,
    })
    let said = answer(3, 12)
    await listPage('changed', () => ({
      agentLog: async () => [entry({ returned: 3 })],
      agentHandedOver: async () => said,
    }))
    const read = await openEntry(/^Read/)
    await click('Show what was handed over', read)
    expect(read.textContent).toContain(
      'The agent was given 3 of 12 messages in this call. This is the whole conversation as it is now, with recognised details replaced.',
    )
    // A message has gone since: "of" would be wrong.
    said = answer(3, 2)
    await click('Hide what was handed over', read)
    await click('Show what was handed over', read)
    expect(read.textContent).toContain('The agent was given 3 messages in this call. This is')
  })

  it('does not offer to show what a read handed over when that was nothing', async () => {
    await listPage('changed', () => ({ agentLog: async () => [entry({ returned: 0 })] }))
    const read = await openEntry(/^Read/)
    expect(read.textContent).not.toContain('Show what was handed over')
    expect(read.textContent).toContain('It was given nothing in this call.')
  })

  it('names the files of a message, and never shows what is in them', async () => {
    const at = AGENT.mail.findIndex((mail) => mail?.messages.some((m) => m.attachments.length))
    const handed = AGENT.mail[at]!
    await listPage('changed', () => ({
      agentLog: async () => [entry({ threads: [{ threadId: at + 1, subject: handed.subject }] })],
      agentHandedOver: async () => ({
        ...handed,
        category: 'Clients',
        reason: 'you chose it',
        messages: handed.messages.map((message) => ({ ...message, date: Date.now() })),
        given: handed.messages.length,
        now: handed.messages.length,
      }),
    }))
    const read = await openEntry(/^Read/)
    await click('Show what was handed over', read)
    const file = handed.messages.flatMap((message) => message.attachments)[0]!
    expect(read.textContent).toContain('Files, by name and size only:')
    expect(read.textContent).toContain(file.name)
    expect(read.textContent!.replace(/\s+/g, ' ')).toContain(
      'Category: Clients, because you chose it',
    )
  })

  it('says why what was handed over cannot be shown, and lets the person ask again', async () => {
    let fails = true
    await listPage('changed', (sample) => ({
      agentHandedOver: async (id) => {
        if (fails) throw AGENT.errors.mailGone
        return sample.agentHandedOver(id)
      },
    }))
    const read = await openEntry('Read ‘Invoice 2041 is due Friday’')
    await click('Show what was handed over', read)
    expect(read.querySelector('[role=alert]')!.textContent).toBe(AGENT.errors.mailGone.message)
    fails = false
    await click('Show what was handed over', read)
    expect(read.querySelector('[role=alert]')).toBeNull()
    expect(read.querySelector('[aria-label="What was handed over"]')).not.toBeNull()
  })

  it('says of a search what narrowed it and what it gave', async () => {
    await listPage('changed')
    const search = await openEntry('Searched for ‘invoice’')
    expect(search.textContent).toContain('Only mail that is: unread.')
    expect(search.textContent).toContain('It was given 1 conversation:')
    expect(search.textContent).toContain('Invoice 2041 is due Friday')
    const names = { account: (id: string) => id, category: () => 'Clients' }
    const filters = JSON.stringify({
      place: 'archive',
      categoryId: 'clients',
      unread: false,
      after: new Date(2026, 11, 1).getTime(),
      before: null,
    })
    expect(narrowed(filters, names)).toMatch(
      /^in Archive, read, in the category ‘Clients’, from .*2026$/,
    )
    expect(narrowed(null, names)).toBe('')
    expect(narrowed('not json', names)).toBe('')
  })

  it('says of a search that found nothing that nothing was given', async () => {
    await listPage('changed', () => ({
      agentLog: async () => [entry({ tool: 'search', query: '  ', threads: [], returned: 0 })],
    }))
    const search = await openEntry('Searched without words')
    expect(search.textContent).toContain('It was given nothing: no mail that it may see matched.')
  })

  it('shows what an agent was told when it was refused', async () => {
    await listPage('changed')
    const refused = await openEntry(/^Refused 4 times/)
    expect(refused.textContent).toContain(`Codex was told: “${AGENT.refusals.write_draft.access}”`)
    expect(refused.textContent).toContain(
      'Refusals of one kind are counted together. The time is that of the first.',
    )
    expect(undoOf(refused)).toBeUndefined()
  })

  it('has words for every change an agent can make, and for every tool', () => {
    const names = {
      account: (id: string) => `${id}@example.com`,
      category: (id: string) => (id === 'gone' ? null : 'Clients'),
    }
    const said = (action: ThreadAction, count = 2) => changed(action, count, names)
    expect(said({ type: 'markRead' })).toBe('Marked 2 conversations as read')
    expect(said({ type: 'markUnread' })).toBe('Marked 2 conversations as unread')
    expect(said({ type: 'favourite' })).toBe('Added 2 conversations to Favourites')
    expect(said({ type: 'unfavourite' })).toBe('Removed 2 conversations from Favourites')
    expect(said({ type: 'archive' }, 12)).toBe('Archived 12 conversations')
    expect(said({ type: 'delete' })).toBe('Moved 2 conversations to Trash')
    expect(said({ type: 'moveToInbox' })).toBe('Moved 2 conversations to Inbox')
    expect(said({ type: 'snooze', until: 1 })).toBe('Snoozed 2 conversations')
    expect(said({ type: 'unsnooze' })).toBe('Unsnoozed 2 conversations')
    expect(said({ type: 'categorize', categoryId: 'clients', learn: false })).toBe(
      'Put 2 conversations in ‘Clients’',
    )
    expect(said({ type: 'categorize', categoryId: 'gone', learn: false })).toBe(
      'Put 2 conversations in a category that is gone now',
    )
    expect(said({ type: 'categorize', categoryId: null, learn: false }, 1)).toBe(
      'Took 1 conversation out of its category',
    )
    expect(said({ type: 'categorize', categoryId: null, learn: false })).toBe(
      'Took 2 conversations out of their categories',
    )
    // No agent can ask for these. If one is ever listed, it is not called something else.
    expect(said({ type: 'junk' })).toBe('Changed 2 conversations')

    const one = (set: Partial<AgentLogEntry>) => happened(listed([entry(set)])[0]!, names)
    expect(one({ tool: 'write_draft', threads: [] })).toBe('Wrote a draft')
    expect(one({ tool: 'change_draft' })).toBe('Changed its draft in ‘Invoice 2041 is due Friday’')
    expect(one({ tool: 'change_draft', threads: [] })).toBe('Changed its draft')
    expect(one({ tool: 'change', threads: [] })).toBe('Changed 0 conversations')
    expect(one({ threads: [{ threadId: 1, subject: ' ' }] })).toBe(
      'Read a conversation with no subject',
    )
    expect(one({ tool: 'search', query: '', returned: null })).toBe('Asked to search without words')
    expect(one({ tool: 'search', refusal: 'No.', accountId: null })).toBe('Refused: search')
    expect(one({ tool: 'undo', refusal: 'No.' })).toBe('Refused: undo in work@example.com')
    expect(one({ tool: 'change_draft', refusal: 'No.', times: 2 })).toBe(
      'Refused 2 times: change to a draft in work@example.com',
    )
  })

  describe('Undo', () => {
    it('stands beside the button that opens the row, not in it, and says what it undoes', async () => {
      await listPage('changed')
      const marked = entryOf('Marked 3 conversations as read')
      const undo = undoOf(marked)!
      expect(opener(marked).contains(undo)).toBe(false)
      expect(undo.getAttribute('aria-label')).toMatch(
        /^Undo: marked 3 conversations as read, .*\d\d?:\d\d/,
      )
      // Second ink, not violet: a page of them would be a page of violet.
      expect(undo.className).toContain('text-ink-2')
      expect(undo.className).not.toContain('accent')
      // Only changes have one.
      const offered = entries()
        .filter(undoOf)
        .map((row) => lines(row)[0])
      expect(offered).toEqual([
        'Archived 2 conversations',
        'Archived 2 conversations',
        'Marked 3 conversations as read',
        'Added 1 conversation to Favourites',
        'Put 1 conversation in ‘Clients’',
      ])
      const names = entries().flatMap((row) => undoOf(row)?.getAttribute('aria-label') ?? [])
      expect(new Set(names).size).toBe(names.length)
    })

    it('puts the mail back and says Undone, with the focus on its row', async () => {
      const { sample } = await listPage('changed')
      const sorted = entryOf('Put 1 conversation in ‘Clients’')
      const was = (await sample.thread(10)).summary.categoryId
      expect(was).toBe('clients')
      undoOf(sorted)!.focus()
      undoOf(sorted)!.click()
      await settle()
      const now = entryOf('Put 1 conversation in ‘Clients’')
      expect(lines(now)).toHaveLength(3)
      expect(lines(now)[2]).toBe('Undone')
      expect(undoOf(now)).toBeUndefined()
      expect((await sample.thread(10)).summary.categoryId).not.toBe('clients')
      expect(document.activeElement).toBe(opener(now))
      expect(log().querySelector('[role=status]')!.textContent).toBe('Undone.')
    })

    it('says for how many it was undone when some have changed since', async () => {
      await listPage('changed')
      undoOf(entryOf('Marked 3 conversations as read'))!.click()
      await settle()
      const now = entryOf('Marked 3 conversations as read')
      expect(lines(now)[2]).toBe('Undone for 2 of 3: the other has changed since')
      expect(undoOf(now)).toBeUndefined()
      expect(log().querySelector('[role=status]')!.textContent).toBe(
        'Undone for 2 of 3: the other has changed since.',
      )
    })

    it('says "the others" when several have changed since', async () => {
      await listPage('changed', () => ({
        undoAgentChange: async () => ({ type: 'undone', count: 9, of: 12 }),
        agentLog: async () => [
          entry({
            tool: 'change',
            change: { type: 'archive' },
            undoToken: 'u',
            threads: Array.from({ length: 12 }, (_, n) => ({ threadId: n + 1, subject: `S${n}` })),
          }),
        ],
      }))
      undoOf(entryOf('Archived 12 conversations'))!.click()
      await settle()
      expect(lines(entries()[0]!)[2]).toBe('Undone for 9 of 12: the others have changed since')
    })

    it('says that the mail has changed since when nothing could be put back', async () => {
      const { sample } = await listPage('changed')
      undoOf(entryOf('Added 1 conversation to Favourites'))!.click()
      await settle()
      const now = entryOf('Added 1 conversation to Favourites')
      expect(lines(now)[2]).toBe('Can no longer be undone: the mail has changed since')
      expect(undoOf(now)).toBeUndefined()
      expect((await sample.thread(8)).summary.favourite).toBe(false)
    })

    it('has words in its place once the change is more than 24 hours old', async () => {
      await listPage('changed')
      const old = entryOf('Archived 1 conversation')
      expect(undoOf(old)).toBeUndefined()
      expect(lines(old)[2]).toBe('Can no longer be undone: more than 24 hours ago')
    })

    it('says so when the app finds the change too old, though the row still offered it', async () => {
      await listPage('changed', () => ({ undoAgentChange: async () => ({ type: 'tooOld' }) }))
      undoOf(entryOf('Put 1 conversation in ‘Clients’'))!.click()
      await settle()
      expect(lines(entryOf('Put 1 conversation in ‘Clients’'))[2]).toBe(
        'Can no longer be undone: more than 24 hours ago',
      )
    })

    it('ends by itself when the change becomes a day old while the page is open', async () => {
      vi.useFakeTimers({ now: Date.now(), toFake: ['setInterval', 'clearInterval', 'Date'] })
      await listPage('changed')
      expect(undoOf(entryOf('Put 1 conversation in ‘Clients’'))).toBeDefined()
      // The clock jumps two hours and the page's own tick notices. Letting every
      // tick of two hours run draws the page 484 times, which took over 5 seconds
      // in CI under coverage.
      vi.setSystemTime(Date.now() + 2 * 3_600_000 + 45_000)
      await vi.advanceTimersByTimeAsync(15_000)
      await settle()
      const now = entryOf('Put 1 conversation in ‘Clients’')
      expect(undoOf(now)).toBeUndefined()
      expect(lines(now)[2]).toBe('Can no longer be undone: more than 24 hours ago')
    })

    it('says who took a change back when the agent did it itself', async () => {
      await listPage('changed')
      const trashed = entryOf('Moved 1 conversation to Trash')
      expect(lines(trashed)[2]).toBe('Undone by Claude Code')
      expect(undoOf(trashed)).toBeUndefined()
      opener(trashed).click()
      await settle()
      expect(trashed.textContent).toMatch(/Put back on .*\d\d?:\d\d/)
    })

    it('raises no toast and leaves the offer of the person’s own Undo alone', async () => {
      await listPage('changed')
      const ui = useUi()
      const own = () => {}
      ui.offerUndo(own)
      undoOf(entryOf('Put 1 conversation in ‘Clients’'))!.click()
      await settle()
      expect(ui.toasts).toHaveLength(0)
      expect(ui.lastUndo).toBe(own)
    })

    it('says so when it failed, and offers it again with the focus on it', async () => {
      await listPage('changed', () => ({
        undoAgentChange: async () => {
          loseFocus()
          throw AGENT.errors.noChange
        },
      }))
      const undo = undoOf(entryOf('Put 1 conversation in ‘Clients’'))!
      undo.focus()
      undo.click()
      await settle()
      expect(useUi().toasts.map((toast) => toast.text)).toEqual([AGENT.errors.noChange.message])
      const again = undoOf(entryOf('Put 1 conversation in ‘Clients’'))!
      expect(again.disabled).toBe(false)
      expect(document.activeElement).toBe(again)
    })

    it('leaves the focus where the person took it while Undo was on its way', async () => {
      await listPage('changed', (sample) => ({
        undoAgentChange: async (call) => {
          ;(control('Clear list', log()).element as HTMLElement).focus()
          return sample.undoAgentChange(call)
        },
      }))
      const undo = undoOf(entryOf('Put 1 conversation in ‘Clients’'))!
      undo.focus()
      undo.click()
      await settle()
      expect(document.activeElement).toBe(control('Clear list', log()).element)
    })
  })

  describe('Clear list', () => {
    it('asks first, with the safe answer first, and says that nothing is undone', async () => {
      const clearAgentLog = vi.fn()
      await listPage('changed', () => ({ clearAgentLog }))
      await click('Clear list', log())
      expect(dialogText()).toContain('Clear the list of what agents did?')
      expect(dialogText()).toContain(
        'This removes every entry, for all agents. It undoes nothing, and no change in the list can be undone afterwards.',
      )
      expect(buttonsOf(dialog()!)).toEqual(['Keep the list', 'Clear list'])
      await click('Keep the list')
      expect(dialog()).toBeNull()
      expect(clearAgentLog).not.toHaveBeenCalled()
      expect(entries().length).toBeGreaterThan(10)
    })

    it('empties the list, and the focus goes to its heading', async () => {
      await listPage('changed')
      await click('Clear list', log())
      await click('Clear list', dialog()!)
      expect(dialog()).toBeNull()
      expect(entries()).toHaveLength(0)
      expect(logText()).toContain('Nothing is listed.')
      expect(() => control('Clear list', log())).toThrow()
      const heading = log().querySelector('h2')!
      expect(heading.id).toBe('what-agents-did')
      expect(document.activeElement).toBe(heading)
      expect(log().querySelector('[role=status]')!.textContent).toBe('The list is cleared.')
    })

    it('stays with it until the list is cleared', async () => {
      let clear = held(async () => {})
      await listPage('changed', (sample) => {
        clear = held(sample.clearAgentLog)
        return { clearAgentLog: clear.call }
      })
      await click('Clear list', log())
      await click('Clear list', dialog()!)
      await click('Keep the list')
      await leave(dialog()!)
      expect(dialog()!.getAttribute('closedby')).toBe('none')
      await clear.go()
      expect(dialog()).toBeNull()
      expect(entries()).toHaveLength(0)
    })

    it('keeps the list and says so when it could not be cleared', async () => {
      await listPage('changed', () => ({
        clearAgentLog: async () => {
          throw { code: 'io', message: 'The list could not be cleared. Try again.' }
        },
      }))
      await click('Clear list', log())
      await click('Clear list', dialog()!)
      expect(useUi().toasts.map((toast) => toast.text)).toEqual([
        'The list could not be cleared. Try again.',
      ])
      expect(entries().length).toBeGreaterThan(10)
    })
  })

  it('shows 50 entries, and older ones when asked', async () => {
    const { sample } = await listPage('changed')
    const all = await sample.agentLog(null)
    expect(all).toHaveLength(50)
    // The row that the page may have cut in two waits for the next page.
    const shown = listed(all).length - 1
    expect(entries()).toHaveLength(shown)
    // By keyboard: the focus goes on to the first of the older rows, as the button may be gone.
    ;(control('Show older').element as HTMLElement).focus()
    await click('Show older')
    expect(entries().length).toBeGreaterThan(shown + 20)
    expect(() => control('Show older')).toThrow()
    expect(document.activeElement).toBe(opener(entries()[shown]!))
    const calls = entries().map((row) => row.getAttribute('data-call'))
    expect(new Set(calls).size).toBe(calls.length)
  })

  it('keeps the older pages when it is read again after Undo', async () => {
    await listPage('changed')
    await click('Show older')
    const before = entries().length
    undoOf(entryOf('Put 1 conversation in ‘Clients’'))!.click()
    await settle()
    expect(entries()).toHaveLength(before)
  })

  it('says so when older entries could not be loaded, and keeps the button', async () => {
    await listPage('changed', (sample) => ({
      agentLog: async (before) => {
        if (before === null) return sample.agentLog(before)
        loseFocus()
        throw { code: 'io', message: 'The list could not be read.' }
      },
    }))
    ;(control('Show older').element as HTMLElement).focus()
    await click('Show older')
    expect(useUi().toasts.map((toast) => toast.text)).toEqual(['The list could not be read.'])
    expect(document.activeElement).toBe(control('Show older').element)
  })

  it('says that nothing is listed, and offers no Clear list', async () => {
    await listPage('neverUsed')
    expect(logText()).toContain('Nothing is listed.')
    expect(() => control('Clear list', log())).toThrow()
  })

  it('says that it is loading only when that takes long', async () => {
    let arrive: (page: AgentLogEntry[]) => void = () => {}
    await agentsPage('changed', () => ({
      agentLog: () => new Promise<AgentLogEntry[]>((done) => (arrive = done)),
    }))
    vi.useFakeTimers({ toFake: ['setTimeout', 'clearTimeout'] })
    watchers.splice(0).forEach((seen) => seen())
    await flushPromises()
    expect(logText()).not.toContain('Loading the list')
    await vi.advanceTimersByTimeAsync(1100)
    expect(log().querySelector('p[role=status]:not(.sr-only)')!.textContent!.trim()).toBe(
      'Loading the list',
    )
    arrive([])
    await vi.advanceTimersByTimeAsync(10)
    expect(logText()).toContain('Nothing is listed.')
  })

  it('says when it could not be loaded, what failed, and tries again', async () => {
    let fails = true
    await listPage('changed', (sample) => ({
      agentLog: async (before) => {
        if (fails) throw { code: 'io', message: 'The mail file could not be read.' }
        return sample.agentLog(before)
      },
    }))
    expect(log().querySelector('[role=alert]')!.textContent!.trim()).toBe(
      'What agents did could not be loaded. The mail file could not be read.',
    )
    fails = false
    await click('Try again', log())
    expect(log().querySelector('[role=alert]')).toBeNull()
    expect(entries().length).toBeGreaterThan(10)
  })

  it('does not move under the pointer when an agent does more, and says that it did', async () => {
    const agentLog = vi.fn()
    const { tell } = await listPage('inUse', (sample) => ({
      agentLog: (before) => (agentLog(before), sample.agentLog(before)),
    }))
    const before = entries().length
    agentLog.mockClear()
    await tell('agent-activity', null)
    expect(agentLog).not.toHaveBeenCalled()
    expect(entries()).toHaveLength(before)
    expect(logText()).toContain('Agents have done more since this list was loaded.')
    await click('Show what is new')
    expect(agentLog).toHaveBeenCalledWith(null)
    expect(logText()).not.toContain('Agents have done more')
  })

  it('offers what is new when the list was loaded empty, or cleared, and agents did more', async () => {
    let filled = false
    const agentLog = vi.fn()
    const { tell } = await listPage('inUse', (sample) => ({
      agentLog: async (before) => {
        agentLog(before)
        return filled ? sample.agentLog(before) : []
      },
    }))
    expect(logText()).toContain('Nothing is listed.')
    expect(() => control('Show what is new', log())).toThrow()

    // Agents filled the list meanwhile. Asking is a look, so the page does not ask by itself.
    filled = true
    agentLog.mockClear()
    await tell('agent-activity', null)
    expect(agentLog).not.toHaveBeenCalled()
    expect(logText()).toContain('Nothing is listed.')
    expect(logText()).toContain('Agents have done more since this list was loaded.')
    await click('Show what is new', log())
    expect(agentLog).toHaveBeenCalledWith(null)
    expect(entries().length).toBeGreaterThan(0)
    expect(logText()).not.toContain('Nothing is listed.')
    expect(logText()).not.toContain('Agents have done more')

    // The same after "Clear list".
    await click('Clear list', log())
    await click('Clear list', dialog()!)
    expect(logText()).toContain('Nothing is listed.')
    await tell('agent-activity', null)
    agentLog.mockClear()
    await click('Show what is new', log())
    expect(agentLog).toHaveBeenCalledWith(null)
    expect(logText()).not.toContain('Agents have done more')
  })

  it('is not there where this package of Deskpost has no agent access', async () => {
    await agentsPage('notOffered')
    expect(pageText()).not.toContain('What agents did')
  })

  it('gives every control of the list a name of its own', async () => {
    await listPage('changed')
    await openEntry('Marked 3 conversations as read')
    const names = [...log().querySelectorAll('button')].map((el) =>
      (el.getAttribute('aria-label') ?? el.textContent!).replace(/\s+/g, ' ').trim(),
    )
    expect(names.every(Boolean)).toBe(true)
    expect(new Set(names).size).toBe(names.length)
  })
})
