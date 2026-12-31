import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Backend } from '@/lib/api'
import type { SampleAgent } from '@/lib/sample/agent'
import { createSampleBackend } from '@/lib/sample/backend'
import type { AgentNews, AgentsState } from '@/lib/types'
import { newsText } from '@/stores/agents'
import { useMail } from '@/stores/mail'
import { useUi } from '@/stores/ui'
import { announcer, click, control, press, settle, start, text } from './helpers'

/** The app on the sample mailbox with what agents did before, and a way to say what Rust says. */
async function mailWindow(
  agent?: SampleAgent,
  replace: (sample: Backend) => Partial<Backend> = () => ({}),
) {
  const sample = createSampleBackend(Date.now(), { agent })
  const { on, tell } = announcer(sample)
  await start({
    ...sample,
    on,
    ...replace(sample),
  })
  return { sample, tell }
}

const foot = () => document.querySelector('nav#sidebar')!.lastElementChild!
const footText = () => foot().textContent!
const line = () => foot().querySelector('[role=group][aria-label="What agents did"]')
const lineText = () => line()?.querySelector('span')?.textContent ?? null
const review = () => control('Review', foot()).element as HTMLButtonElement
/** What a screen reader was told about agents. */
const heard = () => document.querySelector('#agent-news')!.textContent
const heading = () =>
  [...document.querySelectorAll('main h2')].find((h) => h.textContent!.trim() === 'What agents did')

const news = (set: Partial<AgentNews>): AgentNews => ({
  agents: 1,
  name: 'Claude Code',
  read: 0,
  changed: 0,
  ...set,
})

/** The sample's answer with other news in it. */
const saying = (sample: Backend, said: () => Partial<AgentNews>) => ({
  agentsState: async (): Promise<AgentsState> => ({
    ...(await sample.agentsState()),
    news: news(said()),
  }),
})

/** jsdom does not know `inert`, so Vue writes "false" where a browser has no attribute. */
const inert = (el: Element) => el.closest('[inert]:not([inert=false])') !== null
/** Every control the Tab key stops at, in its order. */
const stops = () =>
  [...document.querySelectorAll<HTMLElement>('button, [href], input, select, textarea')].filter(
    (el) => !(el as HTMLButtonElement).disabled && el.tabIndex >= 0 && !inert(el),
  )
/** Tab, until a control with this name has the focus. */
function tabTo(name: RegExp) {
  const all = stops()
  const from = all.findIndex(
    (el) =>
      document.activeElement!.compareDocumentPosition(el) & Node.DOCUMENT_POSITION_FOLLOWING &&
      !document.activeElement!.contains(el),
  )
  const next = all.slice(from).find((el) => name.test(el.getAttribute('aria-label') ?? ''))
  if (!next) throw new Error(`Tab reaches nothing named ${name}`)
  next.focus()
  return next
}
/** Enter or Space on the button with the focus, which a browser makes a click. */
async function activate() {
  ;(document.activeElement as HTMLElement).click()
  await settle()
}

class Watcher {
  observe() {}
  disconnect() {}
}

beforeEach(() => vi.stubGlobal('IntersectionObserver', Watcher))
afterEach(() => vi.unstubAllGlobals())

describe('the words for what agents did', () => {
  it('name the one agent, or say how many, and count conversations', () => {
    expect(newsText(news({}))).toBe('')
    expect(newsText(news({ read: 14, changed: 12 }))).toBe(
      'Claude Code read 14 and changed 12 conversations',
    )
    expect(newsText(news({ agents: 2, name: null, read: 30, changed: 40 }))).toBe(
      '2 agents read 30 and changed 40 conversations',
    )
    expect(newsText(news({ read: 1 }))).toBe('Claude Code read 1 conversation')
    expect(newsText(news({ changed: 1 }))).toBe('Claude Code changed 1 conversation')
    expect(newsText(news({ read: 3, changed: 1 }))).toBe(
      'Claude Code read 3 and changed 1 conversation',
    )
    expect(newsText(news({ read: 1200, changed: 2000 }))).toBe(
      `Claude Code read ${(1200).toLocaleString()} and changed ${(2000).toLocaleString()} conversations`,
    )
  })
})

describe('the sidebar foot, with agents', () => {
  it('says nothing of agents while agent access is off', async () => {
    await mailWindow()
    expect(line()).toBeNull()
    expect(footText()).not.toContain('Agents allowed')
    expect(heard()).toBe('')
  })

  it('says “Agents allowed” after the time of the last check, in third ink, without a dot', async () => {
    await mailWindow('neverUsed')
    expect(line()).toBeNull()
    const status = foot().querySelector('p')!
    expect(status.textContent!.replace(/\s+/g, ' ').trim()).toMatch(/^Checked .+\. Agents allowed$/)
    expect(status.className).toContain('text-ink-3')
    // The words are not cut off in a narrow sidebar: they go on to the next line.
    expect(status.querySelector('.truncate')).toBeNull()
    expect(foot().querySelector('.rounded-full')).toBeNull()
  })

  it('says it after a sync problem too, outside the button that leads to the account', async () => {
    const { tell } = await mailWindow('neverUsed')
    const { accountId } = Object.values(useMail().sync)[0]!
    await tell('sync-state', {
      accountId,
      phase: 'error',
      message: 'Sign in again.',
      lastSuccess: null,
    })
    const problem = control('Sync problem', foot()).element
    expect(problem.textContent).not.toContain('Agents allowed')
    expect(problem.nextElementSibling!.textContent).toBe('Agents allowed')
  })

  it('says what an agent read, with Review, and moves no focus and opens nothing', async () => {
    const before = vi.fn()
    await mailWindow('inUse', (sample) => ({
      agentLog: (older) => (before(older), sample.agentLog(older)),
    }))
    expect(lineText()).toBe('Claude Code read 2 conversations')
    expect(review().className).toContain('underline')
    expect(review().className).toContain('text-ink')
    expect(review().className).not.toContain('accent')
    expect(line()!.contains(document.activeElement)).toBe(false)
    expect(document.querySelector('dialog[open]')).toBeNull()
    expect(useUi().screen).toBe('mail')
    expect(useUi().toasts).toHaveLength(0)
    // Saying it is not looking at the list.
    expect(before).not.toHaveBeenCalled()
    // No way to dismiss it: only Review.
    expect(line()!.querySelectorAll('button')).toHaveLength(1)
  })

  it('counts what two agents read and changed as one total', async () => {
    await mailWindow('changed')
    expect(lineText()).toMatch(/^2 agents read \d+ and changed \d+ conversations$/)
  })

  it('is read out once, and then counts up in place without a word', async () => {
    let said: Partial<AgentNews> = {}
    const { tell } = await mailWindow('neverUsed', (sample) => saying(sample, () => said))
    expect(heard()).toBe('')

    said = { read: 1 }
    await tell('agent-activity', null)
    expect(lineText()).toBe('Claude Code read 1 conversation')
    expect(heard()).toBe('Claude Code read 1 conversation')
    const shown = line()

    said = { read: 14, changed: 12 }
    await tell('agent-activity', null)
    expect(lineText()).toBe('Claude Code read 14 and changed 12 conversations')
    expect(line()).toBe(shown)
    expect(heard()).toBe('Claude Code read 1 conversation')
    expect(useUi().toasts).toHaveLength(0)
  })

  it('asks once more, not once for each call, while an agent is at work', async () => {
    const asked = vi.fn()
    const { tell } = await mailWindow('inUse', (sample) => ({
      agentsState: () => (asked(), sample.agentsState()),
    }))
    asked.mockClear()
    for (let call = 0; call < 20; call++) void tell('agent-activity', null)
    await settle()
    expect(asked.mock.calls.length).toBeLessThanOrEqual(2)
  })

  it('stays as it was when the app does not answer', async () => {
    let fails = false
    const { tell } = await mailWindow('inUse', (sample) => ({
      agentsState: async () => {
        if (fails) throw { code: 'database', message: 'The database is busy.' }
        return sample.agentsState()
      },
    }))
    fails = true
    await tell('agent-activity', null)
    expect(lineText()).toBe('Claude Code read 2 conversations')
    expect(useUi().toasts).toHaveLength(0)
  })

  it('stands after the update line when both are due', async () => {
    const sample = createSampleBackend(Date.now(), { agent: 'inUse', update: 'ready' })
    await start(sample)
    const groups = [...foot().querySelectorAll('[role=group]')].map((group) =>
      group.getAttribute('aria-label'),
    )
    expect(groups).toEqual(['Updates', 'What agents did'])
  })

  it('takes no input while Sortwren is about to restart, like everything else', async () => {
    await mailWindow('inUse')
    expect(inert(review())).toBe(false)
    useUi().blocked = true
    await settle()
    expect(inert(review())).toBe(true)
  })

  it('is in the sidebar that opens over the mail too', async () => {
    vi.stubGlobal('innerWidth', 700)
    await mailWindow('inUse')
    await click('Mailboxes, what agents did')
    expect(lineText()).toBe('Claude Code read 2 conversations')
    await click('Review', foot())
    expect(useUi().drawer).toBe(false)
    expect(document.activeElement).toBe(heading())
  })

  it('goes once the list has been opened', async () => {
    await mailWindow('inUse')
    await click('Review', foot())
    expect(useUi().screen).toBe('settings')
    expect(useUi().section).toBe('agents')
    await click('Back to mail')
    expect(line()).toBeNull()
    expect(heard()).toBe('')
    expect(footText()).toContain('Agents allowed')
  })

  it('goes also when the person leaves before the settings have loaded again', async () => {
    const waiting: (() => void)[] = []
    let held = false
    await mailWindow('inUse', (sample) => ({
      agents: async () => {
        if (held) await new Promise<void>((letGo) => waiting.push(letGo))
        return sample.agents()
      },
      agentLog: async (older) => {
        held = true
        return sample.agentLog(older)
      },
    }))
    await click('Review', foot())
    await click('Back to mail')
    waiting.forEach((letGo) => letGo())
    await settle()
    expect(line()).toBeNull()
    expect(heard()).toBe('')
  })

  it('goes also when the person leaves before the list is there', async () => {
    let letGo = () => {}
    await mailWindow('inUse', (sample) => ({
      agentLog: async (older) => {
        // The app has counted the look, and its answer is on its way.
        const page = await sample.agentLog(older)
        await new Promise<void>((resolve) => (letGo = resolve))
        return page
      },
    }))
    await click('Review', foot())
    await click('Back to mail')
    expect(lineText()).toBe('Claude Code read 2 conversations')
    letGo()
    await settle()
    expect(line()).toBeNull()
    expect(heard()).toBe('')
    expect(useUi().toasts).toHaveLength(0)
  })

  it('does not come back with an answer from before the list was opened', async () => {
    // Each answer is what held when it was asked for, and waits until the test lets it go.
    const waiting: (() => void)[] = []
    let held = false
    const { sample, tell } = await mailWindow('inUse', (sample) => ({
      agentsState: async () => {
        const answer = await sample.agentsState()
        if (held) await new Promise<void>((letGo) => waiting.push(letGo))
        return answer
      },
    }))
    useUi().openSettings('agents')
    await settle()
    held = true
    await tell('agent-activity', null)
    useUi().openSettings('agents', 'what-agents-did')
    await settle()
    expect((await sample.agentsState()).news).toMatchObject({ read: 0, changed: 0 })
    // The later question is answered first.
    while (waiting.length) {
      waiting.pop()!()
      await settle()
    }
    expect(heard()).toBe('')
    await click('Back to mail')
    expect(line()).toBeNull()
  })

  it('asks one question for a call of an agent, also while the settings are open', async () => {
    const asked = vi.fn()
    const { tell } = await mailWindow('inUse', (sample) => ({
      agentsState: () => (asked(), sample.agentsState()),
    }))
    useUi().openSettings('agents')
    await settle()
    asked.mockClear()
    await tell('agent-activity', null)
    expect(asked).toHaveBeenCalledTimes(1)
  })

  it('says that agents are stopped until the list is opened, with Review, also without news', async () => {
    let waits = false
    const before = vi.fn()
    const { tell } = await mailWindow('neverUsed', (sample) => ({
      agentsState: async (): Promise<AgentsState> => ({
        ...(await sample.agentsState()),
        waitForReview: waits,
      }),
      agentLog: async (older) => {
        before(older)
        // The app counts the first page as the look that ends the wait.
        if (older === null) waits = false
        return sample.agentLog(older)
      },
    }))
    expect(line()).toBeNull()

    // Searches, drafts and refusals filled the list: no agent read or changed anything.
    waits = true
    await tell('agent-activity', null)
    const stopped = 'Agents are stopped until you review what they did'
    expect(lineText()).toBe(stopped)
    expect(heard()).toBe(stopped)
    expect(line()!.querySelectorAll('button')).toHaveLength(1)
    expect(line()!.contains(document.activeElement)).toBe(false)
    expect(useUi().toasts).toHaveLength(0)
    // Saying it is not looking at the list.
    expect(before).not.toHaveBeenCalled()

    await click('Review', foot())
    expect(useUi().section).toBe('agents')
    expect(document.activeElement).toBe(heading())
    await click('Back to mail')
    expect(line()).toBeNull()
    expect(heard()).toBe('')
  })

  it('says the stop first and what agents did after it, and reads the stop out', async () => {
    let waits = false
    const { tell } = await mailWindow('inUse', (sample) => ({
      agentsState: async (): Promise<AgentsState> => ({
        ...(await sample.agentsState()),
        waitForReview: waits,
      }),
    }))
    expect(lineText()).toBe('Claude Code read 2 conversations')
    waits = true
    await tell('agent-activity', null)
    const stopped = 'Agents are stopped until you review what they did'
    const parts = [...line()!.children].map((part) => part.textContent!.trim())
    expect(parts).toEqual([`${stopped}.`, 'Claude Code read 2 conversations', 'Review'])
    expect(heard()).toBe(stopped)
    expect(line()!.querySelectorAll('button')).toHaveLength(1)
  })

  it('does not say “Agents allowed” while the switch is on and nothing waits for agents', async () => {
    await mailWindow('neverUsed', (sample) => ({
      agentsState: async (): Promise<AgentsState> => ({
        ...(await sample.agentsState()),
        listening: false,
        notListening: 'The folder for agents could not be made.',
      }),
    }))
    expect(footText()).toMatch(/Checked /)
    expect(footText()).not.toContain('Agents allowed')
  })

  // C26
  it('leads to Undone in two actions, by keyboard: Review, then Undo', async () => {
    const { sample } = await mailWindow('changed')
    expect((await sample.thread(10)).summary.categoryId).toBe('clients')
    const scrolled = vi.spyOn(Element.prototype, 'scrollTo')

    review().focus()
    await activate()
    // The list is there and the focus is on its heading, so Tab goes on into it.
    expect(document.activeElement).toBe(heading())
    expect(scrolled.mock.contexts).toContain(document.querySelector('main'))
    expect(document.querySelector('dialog[open]')).toBeNull()

    const undo = tabTo(/^Undo: put 1 conversation in ‘Clients’/)
    const row = undo.closest('li')!
    expect(row.textContent).not.toContain('Undone')
    await activate()
    // The focus is on the row that was undone, and the row says so.
    expect(row.contains(document.activeElement)).toBe(true)
    expect(document.activeElement!.textContent).toContain('Undone')
    expect((await sample.thread(10)).summary.categoryId).not.toBe('clients')
    scrolled.mockRestore()
  })
})

describe('the commands for agents', () => {
  const offered = () =>
    [...document.querySelectorAll('dialog [role=option]')].map((o) =>
      o.textContent!.replace(/\s+/g, ' ').trim(),
    )

  it('are in the palette, in the App group, without keys', async () => {
    await mailWindow('inUse')
    await press('k', { ctrlKey: true, metaKey: true })
    expect(offered()).toContain('Agent settings')
    expect(offered()).toContain('Review what agents did')
  })

  it('open Settings, Agents: at its top, or at the list with the focus on its heading', async () => {
    await mailWindow('inUse')
    await press('k', { ctrlKey: true, metaKey: true })
    await click('Agent settings')
    expect([useUi().screen, useUi().section]).toEqual(['settings', 'agents'])
    expect(document.activeElement).not.toBe(heading())

    await click('Back to mail')
    await press('k', { ctrlKey: true, metaKey: true })
    await click('Review what agents did')
    expect([useUi().screen, useUi().section]).toEqual(['settings', 'agents'])
    expect(document.activeElement).toBe(heading())
  })

  it('reach the list from another part of the settings, and when it is already open', async () => {
    await mailWindow('inUse')
    useUi().openSettings('agents')
    await settle()
    expect(document.activeElement).not.toBe(heading())
    useUi().openSettings('agents', 'what-agents-did')
    await settle()
    expect(document.activeElement).toBe(heading())
    // A click in the list of sections is not a wish to see the list again.
    await click('General')
    await click('Agents')
    expect(document.activeElement).not.toBe(heading())
  })

  it('do not offer the list where this package has no agent access', async () => {
    await mailWindow('notOffered')
    await press('k', { ctrlKey: true, metaKey: true })
    expect(offered()).toContain('Agent settings')
    expect(offered()).not.toContain('Review what agents did')
  })
})

describe('the other texts that must stay true with agents', () => {
  const show = async (section: 'ai' | 'privacy') => {
    useUi().openSettings(section)
    await settle()
  }

  it('says at the first run that an agent reads mail without a preview', async () => {
    await start({}, { empty: true })
    expect(text()).toContain(
      'AI only if you want itOff until you turn it on. You see each request before it is sent, unless you turn on automatic sorting. An agent you add reads mail without a preview, in the accounts you choose.',
    )
    expect(text()).not.toContain('Off until you add your own key')
  })

  it('keeps what “Your keys” promises to Sortwren’s own requests, and points to Agents', async () => {
    await start()
    await show('ai')
    expect(text()).toContain(
      'Sortwren’s own AI is off until you add a key. Its requests go straight from this computer to the provider, on your own account. Sortwren never trains on your mail. An agent you add does not use these keys, and what it reads goes to its own company: see Agents.',
    )
  })

  it('says under “What was sent to AI” where to find what agents read', async () => {
    await start()
    await show('privacy')
    expect(text()).toContain(
      'Every request of Sortwren’s own AI that carried mail, with its full text, until you clear this list or remove the account. The list is stored only on this computer. What agents read is listed under Agents.',
    )
  })

  it('names agent access and the list of what agents did before erasing everything', async () => {
    await start()
    await show('privacy')
    await click('Erase everything on this computer')
    expect(document.querySelector('dialog[open]')!.textContent!.replace(/\s+/g, ' ')).toContain(
      'This removes all accounts, saved sign-ins, AI keys, stored mail, drafts, rules and settings, agent access and the list of what agents did, and any older mail file that was set aside. Mail at your providers is not touched.',
    )
  })
})
