import type { MailProvider, OauthProvider } from '@/lib/types'

/** Who signs people in in the browser, for the providers that offer it. */
export const BROWSER: Partial<Record<MailProvider, OauthProvider>> = {
  gmail: 'google',
  outlook: 'microsoft',
}
export const BRAND: Record<OauthProvider, string> = { google: 'Google', microsoft: 'Microsoft' }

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
