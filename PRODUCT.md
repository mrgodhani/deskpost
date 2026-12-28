# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

(A Tauri desktop app: the interface is a web view inside a native shell on macOS, Windows and Linux.)

## Stack

Set by the user: Tauri 2 (Rust), SQLite, Vue 3, Tailwind CSS. Node 26 is required for all tooling.

## Users

Solo professionals (founders, freelancers, consultants) and privacy-first individuals who receive a high volume of email. They run several accounts across different providers, handle confidential mail, and return to the app many times a day to clear what has arrived. Their job: work out what needs them, deal with it, and get the rest out of the way without handing their mail to another company.

## Product Purpose

Sortwren is a desktop mail app that sorts, reads and answers mail from every connected account on the user's own machine. It succeeds when a heavy inbox can be cleared quickly and the user can always say where their mail has been.

## Positioning

Private sorting. Sortwren works with Gmail, iCloud, Yahoo, AOL, Fastmail, Proton, Zoho, GMX and other providers that let mail apps sign in with a password over IMAP and SMTP. It keeps mail in a database on the user's computer, explains why each message was sorted where it was, and sends AI requests straight from that computer to the provider the user chose, under the user's own key. There is no Sortwren server in the path. Outlook.com and Microsoft 365 mailboxes cannot be connected.

The combination is the claim. Its parts are not unique, so never write "the only local-first" or "the only BYOK" mail app (checked 26 December 2026):

- Hyperbox (hyperbox.email) is free, open source, local-first and supports IMAP. Its documentation describes AI through signed-in command-line tools, not pasted keys, and no AI categorisation was found.
- Inbox Zero (getinboxzero.com) offers BYOK for all four of the same AI providers, but supports Gmail and Outlook only and processes mail on its servers.
- Superhuman has AI labels, but no AI bring-your-own-key was found on its pages. It says its AI providers are contractually barred from training on user data, so never imply that it trains on mail.

## Operating Context

- Long sessions at a desk plus frequent short check-ins, by day and by night. Light and dark are both everyday conditions.
- Several accounts at once, mixing personal and client mail.
- Heavy keyboard use alongside the mouse.
- Offline reading and searching of mail that has already synced.

## Capabilities and Constraints

- Mail: Gmail, iCloud, Yahoo, AOL, Fastmail, Proton, Zoho, GMX and other providers that let mail apps sign in with a password over IMAP and SMTP. Every account signs in with a password or an app password.
- Outlook.com, Hotmail, Live, MSN and Microsoft 365 mailboxes cannot be connected, because Microsoft does not let mail apps sign in with a password.
- Core actions: read, categorize, favourite, reply, reply all, forward, compose, archive, delete, mark read/unread, search.
- Storage: one encrypted SQLite file on the user's machine. Its key, the mail passwords and the API keys live in the operating system's credential store, never in the database or in files. The Linux snap is the exception: there they are in a file that is encrypted with a secret from the system's keyring. There is no setting for it.
- What the encryption does: a copy of the file alone, for example in a backup, cannot be read. It does not protect against anyone who can use the computer as the user, so never say that nobody else can read the mail. If the key is lost, nobody can open the file. Mail at the provider is downloaded again; drafts, messages waiting to be sent, own categories, rules, settings and the AI log are lost.
- AI providers: OpenAI, Anthropic Claude, Google Gemini, OpenRouter. Bring your own key only.
- AI consent: AI reads an email only when the user asks. Automatic AI sorting is a separate per-account opt-in and is off by default. It can also send earlier messages of the same conversation. It leaves out mail that Sortwren recognises as being about sign-in codes or passwords.
- Hidden from AI: card numbers, bank accounts, identity numbers, dates of birth, passwords, keys, sign-in codes and the parts of links that may give access are always replaced before a request where Sortwren recognises them, without a setting. Email addresses and phone numbers are too, unless the user turns that off. Names, postal addresses, health details and all other content are sent. Recognition can miss some, so never say that sensitive data is not sent.
- Mail must not be used to train AI models, a provider's safety systems included. No provider gets mail until the user confirms, for each key, the conditions under which it does not train on it by its own terms.
- Training on email data is off by default. Sortwren never trains on mail. It sets every request-level privacy control a provider offers (OpenAI and Gemini `store: false`; OpenRouter `data_collection: deny` and `zdr: true`), and these cannot be switched off by accident.
- Sortwren cannot see or change a user's account settings with a provider, and must say so. So it relies on the user's answer and never says that training is impossible. OpenAI needs Zero Data Retention or Modified Abuse Monitoring, because it may otherwise train its safety systems on what some customers send. Gemini needs active billing outside the Contributor Tier, a user of 18 or older, and use for work.
- Automatic sorting without AI runs on local rules.
- Updates: Sortwren asks once whether it may check for updates automatically. On macOS it downloads a new version and installs it on restart or quit. With the `.deb` it only says that one exists. The stores update the MSIX and the snap.
- Appearance: light, dark (midnight blue) and follow-system. The sidebar and conversation list can be resized.
- Platforms: macOS, Windows and Linux. The Windows build must be suitable for Microsoft Store submission. Linux gets a `.deb` and a snap for the Snap Store.

Deferred, and to be stated plainly: calendar. There will be no phone app, and the website does not mention one (decided on 28 December 2026). Snoozed and scheduled mail is handled only while the app is running, or when it next opens.

Decided on 27 December 2026: free and open source under the MIT licence, published by Meet Godhani, with GitHub issues as the public contact.

Undecided: distribution outside the Microsoft Store.

## Brand Commitments

- Name: Sortwren. The brand identity is to be created as part of the first build.
- The user chose the category standard look (clean neutral three-column mail layout, one violet accent) and wants it to look as professional as Linear and Notion. Convention is the commitment: execute it at full quality, without quirks.
- Required by the user: a robust action toolbar when viewing a message, full dark mode, and a settings page for email accounts by provider and AI by provider.

## Evidence on Hand

None yet. No customers, testimonials, benchmarks, press or real screenshots exist. Do not invent them. Any mail shown in demos must be synthetic and labelled as sample data.

## Product Principles

1. Nothing leaves the machine unless the user can see what and where.
2. Sorting must be explainable: every category can say why a message is in it.
3. AI drafts and suggests; the user decides and sends.
4. The common action is one key away and can be undone.
5. When something fails, say what failed, what is safe, and what to do next.

## Accessibility & Inclusion

Target WCAG 2.2 AA: full keyboard operation, visible focus, readable contrast in both themes, reduced-motion support.
