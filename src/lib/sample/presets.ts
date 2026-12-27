import type { MailProvider, ProviderPreset } from '../types'
import addresses from './addresses.json'
import list from './presets.json'

type Known = Pick<ProviderPreset, 'provider' | 'imap' | 'smtp'>

/** The desktop app's own list, recorded by the tests of crates/mail. */
export const PRESETS = list as ProviderPreset[]
/** What the desktop app answers for some domains, recorded with it. It knows more of them. */
const KNOWN = addresses as Partial<Record<string, Known>>

export function presetFor(email: string, provider: MailProvider | null): ProviderPreset {
  const known = KNOWN[email.trim().toLowerCase().split('@').at(-1)!]
  const chosen = provider ?? known?.provider ?? 'custom'
  const preset = PRESETS.find((p) => p.provider === chosen)!
  return known?.provider === chosen ? { ...preset, ...known } : preset
}
