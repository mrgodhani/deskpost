import { flushPromises } from '@vue/test-utils'
import { afterEach, describe, expect, it, vi } from 'vitest'
import type { Backend, BackendEvents } from '@/lib/api'
import { AGENT, type SampleAgent } from '@/lib/sample/agent'
import { createSampleBackend } from '@/lib/sample/backend'
import type { Account, AgentsState, Draft } from '@/lib/types'
import { useMail } from '@/stores/mail'
import { useCompose } from '@/stores/compose'
import { useUi } from '@/stores/ui'
import { click, control, fill, region, settle, start, text } from './helpers'

/** The app on the sample mailbox, and a way to say what Rust says in the background. */
async function listening(replace: Partial<Backend> = {}) {
  const sample = createSampleBackend()
  const handlers = new Map<string, (payload: never) => void>()
  const { api } = await start({
    ...sample,
    on: async (event, handler) => {
      handlers.set(event, handler as never)
      return sample.on(event, handler)
    },
    ...replace,
  })
  const tell = async <K extends keyof BackendEvents>(event: K, payload: BackendEvents[K]) => {
    handlers.get(event)?.(payload as never)
    await settle()
  }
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
      'The original message is quoted below this reply when you send, as it arrived. Sortwren adds it. Claude Code did not write it.',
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
const HELPER = '/Applications/Sortwren.app/Contents/MacOS/sortwren-mcp'

/** Settings, Agents on the sample mailbox, with what agents did before. */
async function agentsPage(
  agent?: SampleAgent,
  replace: (sample: Backend) => Partial<Backend> = () => ({}),
) {
  const sample = createSampleBackend(Date.now(), { agent })
  const handlers = new Map<string, (payload: never) => void>()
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
    on: async (event, handler) => {
      handlers.set(event, handler as never)
      return sample.on(event, handler)
    },
    ...replace(sample),
  })
  useUi().openSettings('agents')
  await settle()
  const tell = async <K extends keyof BackendEvents>(event: K, payload: BackendEvents[K]) => {
    handlers.get(event)?.(payload as never)
    await settle()
  }
  return { sample, calls, tell }
}

const page = () => document.querySelector('main')!
const pageText = () => page().textContent!.replace(/\s+/g, ' ')
const dialog = () => document.querySelector('dialog')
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

describe('Settings, Agents', () => {
  afterEach(() => vi.useRealTimers())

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
    it('is off at first, and says what it is and what no agent can do', async () => {
      await agentsPage()
      expect(master().attributes('aria-checked')).toBe('false')
      expect(pageText()).toContain(
        'Mail that an agent reads goes to the company behind the agent, under that company’s terms. Sortwren cannot see where it goes.',
      )
      const never = [...page().querySelectorAll('h3')].find(
        (h) => h.textContent === 'What no agent can do',
      )!
      const lines = [...never.nextElementSibling!.querySelectorAll('li')]
      expect(lines.length).toBeGreaterThanOrEqual(8)
      expect(lines.length).toBeLessThanOrEqual(9)
      expect(lines.map((li) => li.textContent!.trim())).toContain('Send mail, or schedule it')
      expect(pageText()).toContain(
        'Sortwren also holds back sign-in mail and replaces card numbers and the like where it recognises them. It can miss some, and there is no preview.',
      )
      expect(pageText()).toContain(
        'What Sortwren cannot control: what an agent’s company does with the mail it reads.',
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
        'Let AI agents on this computer connect to Sortwren?',
      )
      expect(dialogText()).toContain('Sortwren then waits for agents on this computer.')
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
      expect(pageText()).toContain('Agent access is off, so none of these can connect.')
      expect(() => control('Add an agent')).toThrow()
    })

    it('says how many connections were refused, only when some were', async () => {
      await agentsPage('changed')
      expect(pageText()).toContain(
        '2 connections were refused since Sortwren started: no valid key.',
      )
      document.body.innerHTML = ''
      const one = (sample: Backend) => ({
        agentsState: async (): Promise<AgentsState> => ({
          ...(await sample.agentsState()),
          refused: 1,
        }),
      })
      await agentsPage('inUse', one)
      expect(pageText()).toContain('1 connection was refused since Sortwren started: no valid key.')
    })

    it('is one line where this package of Sortwren has none', async () => {
      await agentsPage('notOffered')
      expect(page().querySelector('section')!.textContent!.replace(/\s+/g, ' ').trim()).toBe(
        'Agent access Agent access is not available in this version of Sortwren yet. The Mac app and the .deb package for Linux have it.',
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
      expect(pageText()).toContain('Sortwren cannot find its helper program')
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
          `^codex mcp add sortwren --env SORTWREN_AGENT_KEY=${AGENT.keyBegins}[0-9a-f]{${AGENT.keyDigits}} -- ${HELPER}$`,
        ),
      )
      expect(pageText()).toContain('Sortwren shows it only once')
      expect(pageText()).toContain('in the terminal’s history')
      expect(pageText()).toContain('Copy puts it on the clipboard')
      expect(pageText()).toContain('stops working if Sortwren is moved')
      // The sample agent answers at once.
      expect(page().querySelector('[role=status]')!.textContent).toContain(
        'The agent reached Sortwren',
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
          `^claude mcp add --env SORTWREN_AGENT_KEY=${AGENT.keyBegins}[0-9a-f]+ --scope user sortwren -- ${HELPER}$`,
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
        mcpServers: { sortwren: { command: string; env: Record<string, string> } }
      }
      expect(block.mcpServers.sortwren.command).toBe(HELPER)
      expect(block.mcpServers.sortwren.env.SORTWREN_AGENT_KEY).toMatch(/^sortwren_agent_/)
      expect(pageText()).toContain(where)
      expect(rowText(name)).toContain('Never used')
    })

    it('quotes a path that a shell would split', async () => {
      await agentsPage('noContact', (sample) => ({
        agentsState: async () => ({
          ...(await sample.agentsState()),
          helper: "/Users/sam/My Apps/Sam's/sortwren-mcp",
        }),
      }))
      await click('Add an agent')
      await click('Make the command')
      expect(command()).toMatch(/ -- '\/Users\/sam\/My Apps\/Sam'\\''s\/sortwren-mcp'$/)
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
      expect(pageText()).toContain('Run the command in a terminal to finish')
    })

    it('hears of the first contact from the app', async () => {
      const { tell, sample } = await agentsPage('noContact')
      await click('Add an agent')
      await click('Make the command')
      expect(page().querySelector('[role=status]')!.textContent).toContain('Waiting for the agent')
      const { id } = (await sample.agents())[0]!
      await tell('agent-contact', id)
      expect(page().querySelector('[role=status]')!.textContent).toContain(
        'The agent reached Sortwren',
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
        'Run the command in a terminal to finish. If you no longer have it, make a new key to get the command again.',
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
      expect(rowText('Claude Code')).toMatch(/Changes paused until \d\d?:\d\d/)
      const value = row('Claude Code').element.querySelector('.text-warn')!
      expect(value.textContent).toContain('Changes paused until')
      expect(value.querySelector('time')!.getAttribute('datetime')).toMatch(/^\d{4}-\d\d-\d\dT/)

      await click(/^Claude Code/, page())
      const { changes, minutes } = AGENT.limits
      expect(pageText()).toMatch(
        new RegExp(
          `Changes paused until \\d\\d?:\\d\\d( [AP]M)?\\. It changed ${changes} conversations in ${minutes} minutes, the most Sortwren allows\\. It can still read\\. Review what it did below\\.`,
        ),
      )
    })

    it('lets go of the pause when its time has come, without being asked', async () => {
      // Only the clock and what repeats: the page itself still loads as it does.
      vi.useFakeTimers({ now: Date.now(), toFake: ['setInterval', 'clearInterval', 'Date'] })
      await agentsPage('paused')
      expect(rowText('Claude Code')).toContain('Changes paused until')
      await vi.advanceTimersByTimeAsync(8 * 60_000)
      await settle()
      expect(rowText('Claude Code')).not.toContain('Changes paused')
      expect(rowText('Claude Code')).toContain('In use now')
    })

    it('says that changes are stopped until the person has looked', async () => {
      await agentsPage('review')
      expect(row('Claude Code').element.querySelector('.text-warn')!.textContent).toBe(
        'Changes stopped until you review',
      )
      await click(/^Claude Code/, page())
      expect(pageText()).toContain(
        `Changes stopped until you review. It changed ${AGENT.limits.changesBeforeReview.toLocaleString()} conversations since you last looked at what agents did, the most Sortwren allows. It can still read. Review what it did below.`,
      )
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
      expect(dialogText()).toContain('Sortwren cannot see where it goes and shows no preview.')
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
        'Claude Code stops working until you run the new command. Its access stays as it is.',
      )
      expect(buttonsOf(dialog()!)).toEqual(['Keep the key', 'Make a new key'])
      await click('Keep the key')
      expect(calls.renewAgentKey).not.toHaveBeenCalled()

      await click('Make a new key')
      await click('Make a new key', dialog()!)
      const { id } = (await sample.agents())[0]!
      expect(calls.renewAgentKey.mock.calls).toEqual([[id]])
      expect(dialog()).toBeNull()
      expect(command()).toMatch(/^claude mcp add --env SORTWREN_AGENT_KEY=sortwren_agent_/)
      // The name says which agent it is, and the person can say otherwise.
      await fill('Show the command for', 'codex')
      expect(command()).toMatch(/^codex mcp add sortwren /)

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
