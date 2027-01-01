# Product

<!-- impeccable:product-schema 1 -->

## Platform

web

(A Tauri desktop app: the interface is a web view inside a native shell on macOS, Windows and Linux.)

## Stack

Set by the user: Tauri 2 (Rust), SQLite, Vue 3, Tailwind CSS. Node 26 is required for all tooling.

## Users

Solo professionals (founders, freelancers, consultants) and privacy-first individuals who receive a high volume of email. They run several accounts across different providers, handle confidential mail, and return to the app many times a day to clear what has arrived. Their job: work out what needs them, deal with it, and get the rest out of the way, with no company getting their mail unless they chose it. Some already use an AI agent on the same computer, such as Claude Code, Codex or Cursor, and want it to help with their mail on their own terms.

## Product Purpose

Deskpost is a desktop mail app that reads, answers and sorts mail from every connected account on the user's own machine. It succeeds when a heavy inbox can be cleared quickly and the user can always say what Deskpost sent where, and which agent read and changed what. Where the company behind an agent sent mail on, Deskpost cannot say, and no text may suggest that it can.

## Positioning

A mail app first, not a sorter (owner's decision, 1 January 2027). The name alone does not say "mail app", so the line beside it has to: _Your email in one app, on your own computer._ Sorting with a reason is what sets Deskpost apart, and every text says it after that.

Deskpost works with Gmail, iCloud, Yahoo, AOL, Fastmail, Proton, Zoho, GMX and other providers that let mail apps sign in with a password over IMAP and SMTP. It keeps mail in a database on the user's computer, explains why each message was sorted where it was, and sends its own AI requests straight from that computer to the provider the user chose, under the user's own key. An AI agent that the user added on the same computer can search, read and organise mail and write drafts, and never send. There is no Deskpost server in the path. Outlook.com and Microsoft 365 mailboxes cannot be connected.

The combination is the claim. Its parts are not unique, so never write "the only local-first" or "the only BYOK" mail app, or "the only" about agent access (Hyperbox checked 2026-12-29, the other two on 26 December 2026):

- Hyperbox (hyperbox.email), read on 2026-12-29 on its home page, its questions, data and privacy pages and its user guide. It is free and open source under GPL-3.0-or-later, keeps mail on the user's computer and takes any IMAP or JMAP server. Its data page says that mail on disk is not encrypted, and that its own AI is "not out yet" and will go through Claude Code or Codex on the user's computer, and from there to Anthropic or OpenAI under the user's own account. No AI categorisation was found.
- Hyperbox has agent access: a built-in MCP server for Claude Code, Codex and Cursor, off until turned on, with the actions ticked for each account, and Undo for what an agent did. By its pages an agent there can also read PDF attachments, save files and work with the calendar; Deskpost's cannot. Its home page says it does not send mail for an agent without the user's approval; its guide says sending is refused in this version. Its guide says an agent's activity is shown for 30 days. Its privacy page says the app sends anonymous usage data, on by default, with each use of a feature and never mail.
- Where Deskpost's agent access is stricter, say the fact and its limit, never a rank: recognised sign-in mail is kept back and recognised details are replaced before an agent reads, and Deskpost can miss some (Hyperbox's pages describe no such step); every search and read is listed by conversation; agent access and that list are inside the encrypted database; nothing about agent use leaves the computer through Deskpost; sending by an agent does not exist and no text says it does; an agent's draft carries no Bcc and no file, and an agent does not choose who a reply goes to; reading and searching have limits, not only changes.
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
- What the encryption does: a copy of the file alone, for example in a backup, cannot be read. It does not protect against anyone who can use the computer as the user, so never say that nobody else can read the mail. If the key is lost, nobody can open the file. Mail at the provider is downloaded again; drafts, messages waiting to be sent, own categories, rules, settings, the AI log, the agents with their access and the list of what agents did are lost.
- AI providers, for Deskpost's own AI: OpenAI, Anthropic Claude, Google Gemini, OpenRouter. Bring your own key only. An agent does not use these keys.
- AI consent, for Deskpost's own AI: it reads an email only when the user asks, and the user sees each request before it is sent. For a new message it gets the user's instruction and name, the date, the subject, the names in To and whether there is a signature, never stored mail or what is already written. Automatic AI sorting is a separate per-account opt-in and is off by default. It can also send earlier messages of the same conversation. It leaves out mail that Deskpost recognises as being about sign-in codes or passwords. An agent is the second exception to the preview: it reads without one, in the accounts where the user gave it a level, after a consent for each agent and account.
- Hidden from Deskpost's own AI: card numbers, bank accounts, identity numbers, dates of birth, passwords, keys, sign-in codes and the parts of links that may give access are always replaced before a request where Deskpost recognises them, without a setting. Email addresses and phone numbers are too, unless the user turns that off. Names, postal addresses, health details and all other content are sent. Recognition can miss some, so never say that sensitive data is not sent.
- Hidden from agents: the same kinds, card numbers to the parts of links, are replaced where Deskpost recognises them, and a conversation it recognises as letting someone in (a sign-in code or link, a password reset, a password or a key) is kept back whole. Email addresses and phone numbers are not hidden from an agent, whatever the setting, because it could not search by sender or write to someone without them. Recognition goes by words in English and French and by shape. It misses some, and for an agent no preview catches a miss, so never say that sign-in mail or sensitive details are not handed over. An agent that can also browse could ask a site for a password reset and read the mail if Deskpost misses it. A search can confirm a detail that the agent already knows or guesses whole.
- Agent access: an AI agent on the same computer, such as Claude Code, Codex or Cursor, uses mail through tools that Deskpost offers over MCP. Off until the user turns it on. Each agent gets a key and, for each account, one of four levels: "No access", "Read", "Read and organise", "Read, organise and draft". Organising is marking read or unread, favourite, archive, back to the inbox, Trash, snooze and putting in an existing category. The user can pause an agent, give it a new key or remove it, with effect at once. Deskpost must be open.
- What no agent can do, at any level and without a setting: send or schedule mail, delete for good, unsubscribe, load remote images, open links, touch Junk, read what is in an attachment, save or attach files, write a forward, set Bcc, choose who a reply goes to, touch a draft the user wrote or has opened, change categories, rules, accounts or settings, or read a password or key.
- What agents did: every search, read, change and draft is listed, and most refusals of such a call, on the user's computer, by conversation, until the user clears the list (about 10,000 entries, the oldest dropped first, but none that is new since the user last opened the list; opening it counts every entry up to then as seen). Not listed: a refused call from a paused agent or with a wrong key, and a refused call for an agent's accounts or categories. A change can be undone for 24 hours, from the list or by the agent. How much an agent may do in 10 minutes is limited (60 searches, 200 conversations read, 500 changed, 50 drafts), and after 2,000 changed conversations it waits until the user has opened the list. Past 10,000 new entries agents can search, read, change and draft nothing until the list is opened (undo still works).
- The honest limit of agent access, which every text keeps: Deskpost controls only what it hands over and what it lets the agent change. What an agent reads goes on to the company that runs the agent's model, under that company's terms. Deskpost does not know which company that is, shows no preview, sets no privacy control and cannot stop the agent from passing the mail on with its other tools. A message can hold text that tries to instruct an agent; Deskpost limits what the agent can then do, not the attempt. Never say that an agent's company will not train on mail.
- Mail must not be used to train AI models, a provider's safety systems included. No provider gets mail from Deskpost's own AI until the user confirms, for each key, the conditions under which it does not train on it by its own terms.
- Training on email data is off by default. Deskpost never trains on mail. It sets every request-level privacy control a provider offers (OpenAI and Gemini `store: false`; OpenRouter `data_collection: deny` and `zdr: true`), and these cannot be switched off by accident. None of these controls reaches an agent's company.
- Deskpost cannot see or change a user's account settings with a provider, and must say so. So it relies on the user's answer and never says that training is impossible. OpenAI needs Zero Data Retention or Modified Abuse Monitoring, because it may otherwise train its safety systems on what some customers send. Gemini needs active billing outside the Contributor Tier, a user of 18 or older, and use for work.
- Automatic sorting without AI runs on local rules.
- Updates: Deskpost asks once whether it may check for updates automatically. On macOS it downloads a new version and installs it on restart or quit. With the `.deb` it only says that one exists. The stores update the MSIX and the snap.
- Appearance: light, dark (midnight blue) and follow-system. The reading pane is on the right of the conversation list, below it or hidden, and the sidebar is shown or hidden. Both, and the sizes of the sidebar and the list, are kept.
- Platforms: macOS, Windows and Linux. The Windows build must be suitable for Microsoft Store submission. Linux gets a `.deb` and a snap for the Snap Store. Agent access is in the Mac app and the `.deb` only; the Windows and Snap Store packages say that it is not available yet.

Deferred, and to be stated plainly: calendar. For agents also: sending with the user's approval, forwards, what is in attachments, and access narrower than an account. There will be no phone app, and the website does not mention one (decided on 28 December 2026). Snoozed and scheduled mail is handled only while the app is running, or when it next opens.

Decided on 27 December 2026: free and open source under the MIT licence, published by Meet Godhani, with GitHub issues as the public contact.

Undecided: distribution outside the Microsoft Store.

## Brand Commitments

- Name: Deskpost (owner's decision, 1 January 2027). Up to version 0.1.1 it was Sortwren. It is a clean break: no old name is kept, nothing is carried over, and old copies get no updates.
- Logo: "Folded D" (owner's choice, 1 January 2027), a D whose left side folds in like the flap of an envelope. `brand/README.md` has the files and the rules.
- The user chose the category standard look (clean neutral three-column mail layout, one violet accent) and wants it to look as professional as Linear and Notion. Convention is the commitment: execute it at full quality, without quirks.
- Required by the user: a robust action toolbar when viewing a message, full dark mode, and a settings page for email accounts by provider and AI by provider.

## Evidence on Hand

None yet. No customers, testimonials, benchmarks, press or real screenshots exist. Do not invent them. Any mail shown in demos must be synthetic and labelled as sample data.

## Product Principles

1. Deskpost sends nothing from the machine unless the user can see what and where. An agent the user added reads without a preview: the user chooses the agent and the accounts, and sees afterwards what it read and changed, not where its company sent it.
2. Sorting must be explainable: every category can say why a message is in it.
3. Deskpost's own AI drafts and suggests. An agent the user added can also organise mail, within the level the user gave it, and what it changed can be undone. The user decides, and only the user sends.
4. The common action is one key away and can be undone.
5. When something fails, say what failed, what is safe, and what to do next.

## Accessibility & Inclusion

Target WCAG 2.2 AA: full keyboard operation, visible focus, readable contrast in both themes, reduced-motion support.
