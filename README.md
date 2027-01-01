<div align="center">

<br>

<a href="https://deskpost.email">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/lockup-dark.svg">
    <img src="brand/lockup-light.svg" alt="Deskpost" width="300">
  </picture>
</a>

<h3>Your email in one app, on your own computer.</h3>

<p>
A free, open-source mail app for macOS and Linux.<br>
It sorts your inbox and says why, and shows you each request of its own AI before it is sent.
</p>

<p>
  <a href="https://github.com/mrgodhani/deskpost/actions/workflows/ci.yml"><img src="https://github.com/mrgodhani/deskpost/actions/workflows/ci.yml/badge.svg?branch=main" alt="CI status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-MIT-5b5fc7" alt="Licence: MIT"></a>
  <a href="https://github.com/mrgodhani/deskpost/releases/latest"><img src="https://img.shields.io/github/v/release/mrgodhani/deskpost?label=release&color=2e7d4f" alt="Latest release"></a>
</p>

<p>
  <a href="https://deskpost.email"><b>Website</b></a> ·
  <a href="#download"><b>Download</b></a> ·
  <a href="#try-it"><b>Try it</b></a> ·
  <a href="#where-your-mail-goes"><b>Where your mail goes</b></a> ·
  <a href="#build-it"><b>Build it</b></a> ·
  <a href="docs/privacy.md"><b>Privacy</b></a>
</p>

<br>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/inbox-dark.webp">
  <img src="docs/images/inbox-light.webp" alt="The Deskpost inbox: mailboxes and categories on the left, conversations in the middle, and an open message that says it is in Clients because you have written to this sender 14 times" width="100%">
</picture>

<sub>The sample mailbox. The people and messages are invented.</sub>

</div>

<br>

> [!NOTE]
> Deskpost is new, and its first version is out for Mac, Debian and Ubuntu. [Download it](#download), or [try the interface](#try-it) in a browser first. There is no version for Windows yet.
>
> Up to version 0.1.1 it was called Sortwren. Deskpost is installed as a new app: Sortwren does not update to it, and it does not take over mail or settings from Sortwren.

## Download

Get the file for your computer from the [latest release](https://github.com/mrgodhani/deskpost/releases/latest).

| Computer | File | Needs |
| --- | --- | --- |
| Mac, Apple silicon or Intel | ends in `.dmg` | macOS 13.3 or later |
| Debian or Ubuntu, 64-bit Intel or AMD | ends in `.deb` | Ubuntu 22.04 or later, with GNOME Keyring or KWallet. On Ubuntu 22.04 it has to be GNOME Keyring |

There is no version for Windows yet. You do not need the other files there. `SHA256SUMS` lets you check a download.

On a Mac, Deskpost can install new versions itself, and asks once whether it may check for them. On Linux it only tells you that there is one. The [changelog](CHANGELOG.md) says what each version brings.

## What it does

**Does what a mail app should.** Several accounts in one inbox, search, drafts, favourites, snooze, scheduled sending, a delay to call a message back, one-click unsubscribe, blocked remote images, and light and dark themes.

**Sorts your inbox, and says why.** Rules on your computer put mail into categories such as Clients, Money and Travel. Each sorted message gives its reason: _In Clients because you have written to this sender 14 times_. Your own choice always comes first.

**Keeps mail with you.** Synced mail is in an encrypted SQLite database on your computer, where you can read and search it offline. There is no Deskpost server.

**Uses AI on your terms.** Deskpost's own AI is off until you add your own key for OpenAI, Anthropic, Google Gemini or OpenRouter. It can summarise a conversation, draft a reply or a new message, or suggest a category. Deskpost's own AI never sends, moves or deletes mail.

**Lets your AI agent help, within limits.** An agent on the same computer, such as Claude Code, Codex or Cursor, can search, read and organise your mail and write drafts, once you turn agent access on, add the agent and give it an account. It cannot send mail. It reads without a preview, and what it reads goes to the company behind the agent, under that company's terms. What it searched for, read and changed is listed, and you can undo a change for 24 hours. Agent access is in the Mac app and the `.deb`.

**Keeps your hands on the keyboard.** Every common action has a key, <kbd>⌘</kbd> <kbd>K</kbd> or <kbd>Ctrl</kbd> <kbd>K</kbd> finds the rest, and <kbd>Z</kbd> undoes.

## See a request of Deskpost's own AI before it is sent

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/ai-preview-dark.webp">
  <img src="docs/images/ai-preview-light.webp" alt="The preview of an AI request. It names the provider's address, the model, what the request contains, what was removed first, the estimated cost and how long the provider keeps it, above the buttons Send and summarise, and Cancel" width="100%">
</picture>

When you ask Deskpost's own AI about a conversation or for a new message, Deskpost first shows where the request goes, what is in it, what was removed and what it may cost. You can read the full text. Nothing is sent until you agree, and then exactly that text is sent.

- **Some details are replaced first**, where Deskpost recognises them: card and bank numbers, identity numbers, dates of birth, passwords, keys and sign-in codes, and, unless you turn it off, email addresses and phone numbers. It can miss some. Names and everything else in the message are sent.
- **Automatic AI sorting is separate.** It is off by default, and you turn it on for each account. It sends new, unsorted mail without a preview each time.
- **An agent you add is separate too.** It is off by default. An agent reads mail in the accounts you chose for it, without a preview. Deskpost first holds back sign-in mail and replaces the same details, where it recognises them, but not email addresses and phone numbers. Deskpost can miss some, and with no preview nothing catches a miss.
- **Every request is in a log** on your computer, and so is what each agent searched for, read and changed.

What a provider does with a request is up to its own terms, and so is what the company behind an agent does with the mail the agent reads. Deskpost cannot see or change either. The [privacy details](docs/privacy-details.md) say what each AI provider states. Deskpost does not know which company is behind an agent.

## Where your mail goes

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="docs/images/mail-path-dark.svg">
  <img src="docs/images/mail-path-light.svg" alt="On your computer, Deskpost uses an encrypted mail database and the system's credential store. It connects straight to your mail provider over IMAP and SMTP, and to an AI provider only if you set one up with your own key. An AI agent connects to Deskpost only if you add it, and what it reads goes on to the agent's company without a preview" width="100%">
</picture>

An agent you add connects to Deskpost on your computer, over a socket that only your user account can open. Deskpost makes no connection for it and opens no network port. What the agent reads goes on from the agent to the company that runs its model, and Deskpost cannot see where.

A sender's server is contacted only if you load remote images, unsubscribe or open a link. GitHub is contacted when Deskpost checks for updates: when you ask, or automatically if you allow it. The [privacy details](docs/privacy-details.md) explain each connection.

The encryption protects a copy of the database, for example in a backup. It does not protect against someone who can use your computer as you.

## Mail providers

| Works with | Cannot be connected |
| --- | --- |
| Gmail, iCloud, Yahoo, AOL, Fastmail, Proton, Zoho, GMX, and others that let mail apps sign in with a password over IMAP and SMTP | Outlook.com, Hotmail, Live, MSN and Microsoft 365, because Microsoft does not let mail apps sign in with a password |

Some providers ask you to create an app password. Proton needs Proton Mail Bridge on the same computer, which requires a paid Proton plan. There is no calendar and no mobile app.

## Try it

To look around before you install the app, run the interface in your browser on a sample mailbox. It needs no mail account and no Rust, only Node 26 and pnpm 12.

```sh
git clone https://github.com/mrgodhani/deskpost.git
cd deskpost
pnpm install
pnpm dev
```

Then open <http://localhost:1420>. For the first-run screens, open <http://localhost:1420/#welcome>. To see what an agent did, open <http://localhost:1420/#agent=changed> and go to Settings, Agents.

<details>
<summary><b>Keys to start with</b></summary>

<br>

| Key | Action | Key | Action |
| --- | --- | --- | --- |
| <kbd>J</kbd> / <kbd>K</kbd> | Next or previous conversation | <kbd>C</kbd> | New message |
| <kbd>E</kbd> | Archive | <kbd>R</kbd> | Reply |
| <kbd>H</kbd> | Snooze | <kbd>L</kbd> | Change category |
| <kbd>S</kbd> | Favourite | <kbd>I</kbd> | Ask AI |
| <kbd>/</kbd> | Search | <kbd>Z</kbd> | Undo |

Press <kbd>?</kbd> in the app for all of them.

</details>

## Build it

### Requirements

- Node 26 (`nvm use` reads `.nvmrc`)
- pnpm 12
- Rust 1.98 or later
- The [Tauri 2 system packages](https://v2.tauri.app/start/prerequisites/) for your platform
- To build OpenSSL on Windows: [Strawberry Perl](https://strawberryperl.com/) on your `PATH`, which includes the assembler NASM
- To build OpenSSL on Linux: Perl with its core modules, and `make`

The app needs macOS 13.3 or later, Windows with the WebView2 runtime, or Linux with WebKitGTK 4.1 and a Secret Service such as GNOME Keyring or KWallet. The snap also needs xdg-desktop-portal.

### Run

```sh
pnpm install
pnpm app
```

`npm run app` works too. If `pnpm dev` is already running, the app uses it.

### Package

```sh
pnpm tauri build
```

Packages are written to `target/release/bundle`: a disk image on macOS and a `.deb` on Linux. They are not signed unless you set up signing. The build first makes the list of licences of other software (`pnpm notices`).

## Contribute

[Issues](https://github.com/mrgodhani/deskpost/issues) are the place for bugs and ideas. They are public, so never post real mail, addresses or keys. Report a vulnerability privately, as the [security policy](SECURITY.md) describes.

Before you open a pull request, run:

```sh
pnpm lint && pnpm typecheck && pnpm test
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Tests use synthetic mail and never contact a mail server, an AI provider or GitHub.

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/), for example `fix: keep the draft when sending fails`. `pnpm install` sets up a [husky](https://typicode.github.io/husky/) hook that rejects other messages.

### Where things are

Deskpost is built with [Tauri 2](https://v2.tauri.app/) and Rust, SQLite, [Vue 3](https://vuejs.org/), TypeScript and Tailwind CSS 4.

| Path | What it holds |
| --- | --- |
| `src/` | Vue interface. Makes no network requests of its own |
| `src-tauri/` | Desktop shell: commands, sync, outbox, credential store, updates, agent access and its helper `deskpost-mcp`, app configuration |
| `crates/core` | Data model, SQLite store, search, sorting rules, HTML sanitising |
| `crates/mail` | IMAP, SMTP, message parsing and building |
| `crates/ai` | AI provider requests and redaction, also of what an agent is given |
| `scripts/licences` | The list of licences of other software in the app |
| `packaging/linux` | Takes out of the `.deb` what Deskpost does not use, and makes the snap |
| `packaging/windows` | MSIX package for the Microsoft Store |
| `brand/` | Logo files and how to use them |

| Read | For |
| --- | --- |
| [Architecture](docs/architecture.md) | How the parts fit together, and the rules that must hold |
| [Product](PRODUCT.md) | What Deskpost is for |
| [Design](DESIGN.md) | How the interface looks and behaves |
| [Privacy policy](docs/privacy.md) and [details](docs/privacy-details.md) | Connections, AI providers, agents, and what stays after deleting |
| [Release](docs/release.md) | Signing, Store submission, rollback and smoke test |

## Licence

[MIT](LICENSE), Copyright (c) 2026 Meet Godhani. The app also contains software by others. About lists it with its licences.
