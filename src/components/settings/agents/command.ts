/** The agents Deskpost has a ready command or settings block for. */
export type AgentKind = 'claude' | 'codex' | 'cursor' | 'other'

export const KINDS: { id: AgentKind; name: string }[] = [
  { id: 'claude', name: 'Claude Code' },
  { id: 'codex', name: 'Codex' },
  { id: 'cursor', name: 'Cursor' },
  { id: 'other', name: 'Other' },
]

/** Deskpost keeps only the name the person gave, so the name has to say which agent it is. */
export function kindOf(name: string): AgentKind {
  const known = name.toLowerCase()
  return (['claude', 'codex', 'cursor'] as const).find((kind) => known.includes(kind)) ?? 'other'
}

/** Whether the agent gets a block for its settings file. The others get a command. */
export const isBlock = (kind: AgentKind) => kind === 'cursor' || kind === 'other'

/** Where the helper reads the key: its environment, never an argument (`deskpost-mcp.rs`). */
const KEY = 'DESKPOST_AGENT_KEY'

/** As a shell reads one word. Agent access is on Macs and Linux only. */
const word = (text: string) =>
  /^[\w@%+=:,./-]+$/.test(text) ? text : `'${text.replaceAll("'", "'\\''")}'`

/**
 * What the person pastes: a command for a terminal, or a block for the agent's settings file. It
 * holds the agent's key, so it is shown and never kept.
 */
export function commandFor(kind: AgentKind, helper: string, key: string): string {
  // `--scope user`: in every project, not only in the folder the terminal is in. It stands after
  // `--env`, which takes every word that follows it until the next option.
  if (kind === 'claude')
    return `claude mcp add --env ${KEY}=${key} --scope user deskpost -- ${word(helper)}`
  if (kind === 'codex') return `codex mcp add deskpost --env ${KEY}=${key} -- ${word(helper)}`
  return JSON.stringify(
    { mcpServers: { deskpost: { command: helper, env: { [KEY]: key } } } },
    null,
    2,
  )
}
