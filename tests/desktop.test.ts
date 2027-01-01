import { readdirSync, readFileSync } from 'node:fs'
import { describe, expect, it, vi } from 'vitest'
import { desktopBackend } from '@/lib/desktop'
import type { Message } from '@/lib/types'

const { invoke, listen } = vi.hoisted(() => ({
  invoke: vi.fn<(name: string, args?: unknown) => Promise<unknown>>(async () => null),
  listen: vi.fn<(name: string, handler: (e: { payload: unknown }) => void) => Promise<() => void>>(
    async () => () => {},
  ),
}))
vi.mock('@tauri-apps/api/core', () => ({ invoke }))
vi.mock('@tauri-apps/api/event', () => ({ listen }))

// The Rust side, read as text. The patterns fit what rustfmt writes. Each test also counts what it
// found in another way, so that a pattern which no longer fits fails and does not pass on nothing.
const read = (path: string) => readFileSync(path, 'utf8').replaceAll('\r\n', '\n')
const all = (text: string, pattern: RegExp) => [...text.matchAll(pattern)].map((m) => m[1]!)
const sorted = (list: string[]) => [...list].sort()
const camel = (name: string) => name.replace(/_(\w)/g, (_, letter: string) => letter.toUpperCase())

/** What the interface has to send for each command: its arguments without those Tauri adds. */
function rustArguments(): Record<string, string[]> {
  const command =
    /^#\[tauri::command(?:\(async\))?\]\n(?:\/\/\/.*\n)*pub (?:async )?fn (\w+)\(([^)]*)\) (?:->|\{)/gm
  const found = [...read('src-tauri/src/commands.rs').matchAll(command)]
  return Object.fromEntries(
    found.map(([, name, list]) => [
      name!,
      sorted(all(list!, /(\w+): (?!AppHandle\b|Shared<|State<)/g).map(camel)),
    ]),
  )
}

/** The names in an interface, or in a type made with `Pick`. */
function typeKeys(path: string, name: string): string[] {
  const body = read(path).match(
    new RegExp(`^export (?:interface|type) ${name} [^]*?^[}>]$`, 'm'),
  )![0]
  const picked = body.startsWith('export type')
  return sorted(all(body, picked ? /'(\w+)'/g : /^ {2}'?([\w-]+)'?\??: /gm))
}

describe('desktop backend', () => {
  it('sends every call to its own Rust command', async () => {
    const skip = new Set(['sample', 'on'])
    const calls = Object.entries(desktopBackend).filter(([name]) => !skip.has(name))
    for (const [, call] of calls) await (call as (...a: unknown[]) => Promise<unknown>)('a', 'b')
    const names = invoke.mock.calls.map((c) => c[0])
    expect(names).toHaveLength(calls.length)
    expect(new Set(names).size).toBe(calls.length)

    // A command missing from any of these would fail only when it is used.
    const { permissions } = JSON.parse(read('src-tauri/capabilities/main.json')) as {
      permissions: string[]
    }
    const allowed = permissions.filter((p) => p.startsWith('allow-'))
    expect(sorted(all(read('src-tauri/src/lib.rs'), /commands::(\w+),/g))).toEqual(sorted(names))
    expect(sorted(all(read('src-tauri/build.rs'), /^ {4}"([a-z_]+)",$/gm))).toEqual(sorted(names))
    expect(sorted(allowed.map((p) => p.slice(6).replaceAll('-', '_')))).toEqual(sorted(names))

    // Rust takes a missing `Option` for `None` and says nothing, so a wrong name goes unnoticed.
    const sent = invoke.mock.calls.map(([name, args]) => [name, sorted(Object.keys(args ?? {}))])
    expect(rustArguments()).toEqual(Object.fromEntries(sent))
  })

  it('knows every event Rust sends, and no other', () => {
    const sources = readdirSync('src-tauri/src', { recursive: true, encoding: 'utf8' })
      .map((path) => path.replaceAll('\\', '/'))
      .filter((path) => path.endsWith('.rs') && !/^(tests|bin)\//.test(path))
      .map((path) => ({ path, text: read(`src-tauri/src/${path}`) }))
    // `tell` is the one way to the window, and is always given the name itself.
    expect(sources.filter((s) => /\bEmitter\b/.test(s.text)).map((s) => s.path)).toEqual([
      'commands.rs',
    ])
    const code = sources.map((s) => s.text).join('\n')
    const events = all(code, /\btell\(\s*&?\w+,\s*"([\w-]+)"/g)
    expect(events).toHaveLength(code.match(/\btell\(/g)!.length)
    expect(sorted([...new Set(events)])).toEqual(typeKeys('src/lib/api.ts', 'BackendEvents'))
  })

  it('names every field that Rust would otherwise fill in without a word', () => {
    const model = read('crates/core/src/model.rs')
    // A struct with `default` as a whole, wherever the word stands in its attribute.
    const filled =
      /^#\[serde\((?:[^)]*, )?default(?:, [^)]*)?\)\]\n(?:#.*\n)*pub struct (\w+) \{\n([^]*?)^\}/gm
    const structs = [...model.matchAll(filled)].map(([, name, body]) => {
      // A field with a JSON name of its own would need to be read here too.
      expect(body, name).not.toMatch(/serde\([^)]*rename/)
      return [name!, sorted(all(body!, /^ {4}pub (\w+): /gm).map(camel))] as const
    })
    expect(structs.map(([name]) => name)).toEqual(['AccountPatch', 'Settings'])
    for (const [name, fields] of structs)
      expect(fields, name).toEqual(typeKeys('src/lib/types.ts', name))
  })

  it('passes arguments by the names Rust expects', async () => {
    invoke.mockClear()
    await desktopBackend.messageFrame(7, false)
    await desktopBackend.setAiKey('openai', 'k')
    await desktopBackend.updateAccount('a', { displayName: 'A' })
    await desktopBackend.restartToUpdate(true)
    expect(invoke.mock.calls).toEqual([
      ['message_frame', { id: 7, allowRemote: false }],
      ['ai_key_set', { provider: 'openai', key: 'k' }],
      ['account_update', { id: 'a', patch: { displayName: 'A' } }],
      ['update_restart', { saved: true }],
    ])
  })
  it('asks for a reply by the id of its message, which Rust reads from its own store', async () => {
    invoke.mockClear()
    const message = { id: 7, threadId: 3, subject: 'Plan' } as Message
    await desktopBackend.reply(message, 'replyAll', 'Yes.')
    expect(invoke.mock.calls).toEqual([
      ['reply_start', { messageId: 7, kind: 'replyAll', body: 'Yes.' }],
    ])
  })
  it("asks for an agent's draft by its id", async () => {
    invoke.mockClear()
    await desktopBackend.openDraft(12)
    expect(invoke.mock.calls).toEqual([['draft_open', { id: 12 }]])
  })
  it('asks about agents by the names Rust expects', async () => {
    invoke.mockClear()
    await desktopBackend.agentsState()
    await desktopBackend.allowAgents(true)
    await desktopBackend.agents()
    await desktopBackend.addAgent('Claude Code')
    await desktopBackend.pauseAgent(3, true)
    await desktopBackend.renewAgentKey(3)
    await desktopBackend.removeAgent(3)
    await desktopBackend.setAgentLevel(3, 'work', 'organise', true)
    expect(invoke.mock.calls).toEqual([
      ['agents_state'],
      ['agents_allow', { allowed: true }],
      ['agents_list'],
      ['agent_add', { name: 'Claude Code' }],
      ['agent_pause', { id: 3, paused: true }],
      ['agent_key_renew', { id: 3 }],
      ['agent_remove', { id: 3 }],
      ['agent_level_set', { id: 3, accountId: 'work', level: 'organise', consent: true }],
    ])
  })
  it("hands on an agent's key from the two calls that make one, as it came", async () => {
    const key = `deskpost_agent_${'0'.repeat(64)}`
    const agent = { id: 3, name: 'Codex', paused: false, createdAt: 1, lastUsedAt: null }
    invoke.mockResolvedValueOnce({ agent: { ...agent, access: [] }, key })
    expect((await desktopBackend.addAgent('Codex')).key).toBe(key)
    invoke.mockResolvedValueOnce(key)
    expect(await desktopBackend.renewAgentKey(3)).toBe(key)
  })
  it('asks about what agents did by the names Rust expects', async () => {
    invoke.mockClear()
    await desktopBackend.agentLog(null)
    await desktopBackend.agentLog(41)
    await desktopBackend.undoAgentChange(17)
    await desktopBackend.clearAgentLog()
    await desktopBackend.agentHandedOver(23)
    expect(invoke.mock.calls).toEqual([
      ['agent_log', { before: null }],
      ['agent_log', { before: 41 }],
      ['agent_log_undo', { change: 17 }],
      ['agent_log_clear'],
      ['agent_log_handed_over', { id: 23 }],
    ])
  })
  it('hands on how an undo went, and what agents report', async () => {
    invoke.mockResolvedValueOnce({ type: 'undone', count: 9, of: 12 })
    expect(await desktopBackend.undoAgentChange(17)).toEqual({ type: 'undone', count: 9, of: 12 })
    listen.mockClear()
    const contact = vi.fn()
    const activity = vi.fn()
    await desktopBackend.on('agent-contact', contact)
    await desktopBackend.on('agents-changed', activity)
    await desktopBackend.on('agent-activity', activity)
    expect(listen.mock.calls.map((call) => call[0])).toEqual([
      'agent-contact',
      'agents-changed',
      'agent-activity',
    ])
    listen.mock.calls[0]![1]({ payload: 3 })
    listen.mock.calls[2]![1]({ payload: null })
    expect(contact).toHaveBeenCalledWith(3)
    expect(activity).toHaveBeenCalledWith(null)
  })
  it('asks for the servers of an address, with or without a provider', async () => {
    invoke.mockClear()
    await desktopBackend.accountPresetFor('a@gmx.de', null)
    await desktopBackend.accountPresetFor('a@okafor.example', 'gmail')
    expect(invoke.mock.calls).toEqual([
      ['account_preset_for', { email: 'a@gmx.de', provider: null }],
      ['account_preset_for', { email: 'a@okafor.example', provider: 'gmail' }],
    ])
  })
  it('lets a Rust error through and unwraps event payloads', async () => {
    invoke.mockRejectedValueOnce({ code: 'offline', message: 'No connection.', retryable: true })
    await expect(desktopBackend.accounts()).rejects.toMatchObject({ code: 'offline' })
    const seen = vi.fn()
    await desktopBackend.on('link-clicked', seen)
    listen.mock.calls[0]![1]({ payload: 'https://a.example' })
    expect(seen).toHaveBeenCalledWith('https://a.example')
  })
})
