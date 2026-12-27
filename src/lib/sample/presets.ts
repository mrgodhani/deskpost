import type { MailProvider, ProviderPreset } from '../types'
import addresses from './addresses.json'
import microsoft from './microsoft.json'
import list from './presets.json'

type Known = Pick<ProviderPreset, 'provider' | 'imap' | 'smtp'>

/** The desktop app's own list, recorded by the tests of crates/mail. */
export const PRESETS = list as ProviderPreset[]
/** What the desktop app answers for some domains, recorded with it. It knows more of them. */
const KNOWN = addresses as Partial<Record<string, Known>>

const domainOf = (email: string) => email.trim().toLowerCase().split('@').at(-1)!

/** Throws what the desktop app says about an address, or a server, that lets no mail app in. */
export function refuseMicrosoft(email: string, hosts: string[] = []) {
  if (microsoft.domains.includes(domainOf(email))) throw microsoft.address
  if (hosts.some((host) => microsoft.servers.includes(host.trim().toLowerCase())))
    throw microsoft.server
}

export function presetFor(email: string, provider: MailProvider | null): ProviderPreset {
  refuseMicrosoft(email)
  const known = KNOWN[domainOf(email)]
  const chosen = provider ?? known?.provider ?? 'custom'
  const preset = PRESETS.find((p) => p.provider === chosen)!
  return known?.provider === chosen ? { ...preset, ...known } : preset
}
