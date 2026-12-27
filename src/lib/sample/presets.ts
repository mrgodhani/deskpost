import type { ProviderPreset, ServerConfig } from '../types'

const imap = (host: string): ServerConfig => ({ host, port: 993, tls: 'implicit' })
const smtps = (host: string): ServerConfig => ({ host, port: 465, tls: 'implicit' })
const submission = (host: string): ServerConfig => ({ host, port: 587, tls: 'starttls' })

/** For the sample mailbox. The desktop app reads the real list from Rust. */
export const PRESETS: ProviderPreset[] = [
  {
    provider: 'gmail',
    name: 'Gmail',
    imap: imap('imap.gmail.com'),
    smtp: smtps('smtp.gmail.com'),
    auth: ['oauth', 'password'],
    instructions:
      'Sign in with Google in your browser. To use an app password instead, turn on 2-Step Verification, create an app password in your Google Account, and paste it here.',
    helpUrl: 'https://support.google.com/accounts/answer/185833',
  },
  {
    provider: 'outlook',
    name: 'Outlook and Microsoft 365',
    imap: imap('outlook.office365.com'),
    smtp: submission('smtp.office365.com'),
    auth: ['oauth'],
    instructions:
      'Microsoft only allows browser sign-in. Work accounts may need approval from your administrator.',
    helpUrl: 'https://support.microsoft.com/en-us/outlook/settings-for-imap',
  },
  {
    provider: 'icloud',
    name: 'iCloud Mail',
    imap: imap('imap.mail.me.com'),
    smtp: submission('smtp.mail.me.com'),
    auth: ['password'],
    instructions:
      'Create an app-specific password in your Apple Account. Your normal password will not work.',
    helpUrl: 'https://support.apple.com/102654',
  },
  {
    provider: 'yahoo',
    name: 'Yahoo Mail',
    imap: imap('imap.mail.yahoo.com'),
    smtp: smtps('smtp.mail.yahoo.com'),
    auth: ['password'],
    instructions: 'Create an app password in your Yahoo account security settings.',
    helpUrl: 'https://help.yahoo.com/kb/SLN15241.html',
  },
  {
    provider: 'aol',
    name: 'AOL Mail',
    imap: imap('imap.aol.com'),
    smtp: smtps('smtp.aol.com'),
    auth: ['password'],
    instructions: 'Create an app password in your AOL account security settings.',
    helpUrl: 'https://help.aol.com',
  },
  {
    provider: 'fastmail',
    name: 'Fastmail',
    imap: imap('imap.fastmail.com'),
    smtp: smtps('smtp.fastmail.com'),
    auth: ['password'],
    instructions: 'Create an app password in Fastmail. Basic plans do not include IMAP.',
    helpUrl: 'https://www.fastmail.help/hc/en-us/articles/360058752854',
  },
  {
    provider: 'proton',
    name: 'Proton Mail',
    imap: { host: '127.0.0.1', port: 1143, tls: 'loopback' },
    smtp: { host: '127.0.0.1', port: 1025, tls: 'loopback' },
    auth: ['password'],
    instructions:
      'Install Proton Mail Bridge, which needs a paid plan, and copy the password it shows.',
    helpUrl: 'https://proton.me/mail/bridge',
  },
  {
    provider: 'zoho',
    name: 'Zoho Mail',
    imap: imap('imap.zoho.com'),
    smtp: smtps('smtp.zoho.com'),
    auth: ['password'],
    instructions:
      'Turn on IMAP in Zoho Mail settings first. Use an app password if you have two-factor sign-in.',
    helpUrl: 'https://www.zoho.com/mail/help/imap-access.html',
  },
  {
    provider: 'gmx',
    name: 'GMX',
    imap: imap('imap.gmx.com'),
    smtp: smtps('mail.gmx.com'),
    auth: ['password'],
    instructions: 'Turn on "POP3 and IMAP" in GMX settings first.',
    helpUrl: 'https://support.gmx.com/pop-imap/toggle.html',
  },
  {
    provider: 'custom',
    name: 'Other (IMAP and SMTP)',
    imap: null,
    smtp: null,
    auth: ['password'],
    instructions: 'Ask your mail provider for its IMAP and SMTP server names and ports.',
    helpUrl: null,
  },
]
