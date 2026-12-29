import { AGENT_LOG_PAGE, type Backend } from '../api'
import type * as T from '../types'
import { clone, fail } from './shared'

type Calls = Pick<
  Backend,
  | 'agentsState'
  | 'allowAgents'
  | 'agents'
  | 'addAgent'
  | 'pauseAgent'
  | 'renewAgentKey'
  | 'removeAgent'
  | 'setAgentLevel'
  | 'agentLog'
  | 'undoAgentChange'
  | 'clearAgentLog'
  | 'agentHandedOver'
>

/** Where the helper is in the Mac app. The sample mailbox starts nothing. */
const HELPER = '/Applications/Sortwren.app/Contents/MacOS/sortwren-mcp'

/** Made up, and shaped like a real one. Nothing listens, so it opens nothing. */
const sampleKey = (count: number) =>
  `sortwren_agent_${'5a3c9e17b2d46f80'.repeat(4).slice(0, 60)}${count.toString(16).padStart(4, '0')}`

const folded = (name: string) => name.trim().split(/\s+/).join(' ').toLowerCase()

/**
 * Agents in memory, with what `Core` and the store check: a name of its own, and consent for the
 * first level in an account. No agent connects, so none is ever in use and nothing is listed.
 */
export function createAgents(hasAccount: (id: string) => boolean): {
  calls: Calls
  accountRemoved(id: string): void
} {
  let allowed = false
  let agents: T.Agent[] = []
  let log: T.AgentLogEntry[] = []
  let nextId = 1
  let keys = 0
  const one = (id: number) =>
    agents.find((agent) => agent.id === id) ??
    fail('not_found', 'That agent no longer exists. Refresh the list and try again.')

  const calls: Calls = {
    agentsState: async () => ({ offered: true, allowed, helper: HELPER, refused: 0 }),
    allowAgents: async (on) => {
      allowed = on
    },
    agents: async () =>
      clone(agents).map((agent) => ({ ...agent, inUse: false, changesStopped: null })),
    addAgent: async (given) => {
      const name = given.trim()
      if (!name) fail('agent_name', 'Give the agent a name, so that you can tell it from others.')
      if ([...name].length > 40)
        fail(
          'agent_name',
          "An agent's name can have up to 40 characters on one line, all of them visible. Choose a shorter name, or type it again.",
        )
      if (agents.some((agent) => folded(agent.name) === folded(name)))
        fail(
          'agent_name',
          'Another agent has this name. Choose a different one, so that you can tell them apart.',
        )
      const agent: T.Agent = {
        id: nextId++,
        name,
        paused: false,
        createdAt: Date.now(),
        lastUsedAt: null,
        access: [],
      }
      agents.push(agent)
      return { agent: clone(agent), key: sampleKey(++keys) }
    },
    pauseAgent: async (id, paused) => {
      one(id).paused = paused
    },
    renewAgentKey: async (id) => {
      one(id)
      return sampleKey(++keys)
    },
    removeAgent: async (id) => {
      one(id)
      agents = agents.filter((agent) => agent.id !== id)
    },
    setAgentLevel: async (id, accountId, level, consent) => {
      const agent = one(id)
      if (!hasAccount(accountId))
        fail('not_found', 'That account no longer exists. Refresh the list and try again.')
      const agreed = agent.access.find((access) => access.accountId === accountId)
      if (agreed) agreed.level = level
      else if (level !== 'none') {
        if (!consent)
          fail(
            'agent_consent',
            'This agent has not been allowed in this account yet, so nothing was changed. Choose its access in Settings, Agents, and confirm it there.',
          )
        agent.access.push({ accountId, level })
      }
    },
    agentLog: async (before) =>
      clone(log.filter((entry) => before === null || entry.id < before).slice(0, AGENT_LOG_PAGE)),
    undoAgentChange: async () =>
      fail(
        'agent_change',
        'This change is no longer in the list, so it cannot be undone from here. Nothing was changed.',
      ),
    clearAgentLog: async () => {
      log = []
    },
    agentHandedOver: async () =>
      fail(
        'agent_entry',
        'Only a read that is still in the list can be shown again. Load the list again.',
      ),
  }
  return {
    calls,
    accountRemoved: (id) => {
      for (const agent of agents)
        agent.access = agent.access.filter((access) => access.accountId !== id)
      log = log.filter((entry) => entry.accountId !== id)
    },
  }
}
