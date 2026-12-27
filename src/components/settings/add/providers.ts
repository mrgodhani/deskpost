import type { MailProvider } from '@/lib/types'

/** What the provider calls the password that a mail app needs. */
const PASSWORDS: Partial<Record<MailProvider, string>> = {
  icloud: 'App-specific password',
  proton: 'Bridge password',
  // The usual one works here, until two-factor authentication is on.
  zoho: 'Password or app password',
  gmx: 'Password or app password',
  custom: 'Password',
}
export const passwordName = (provider: MailProvider) => PASSWORDS[provider] ?? 'App password'
