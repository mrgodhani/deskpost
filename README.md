# Sortwren

A desktop mail app for macOS, Windows and Linux that sorts, reads and answers mail. It works with Gmail, iCloud, Yahoo, AOL, Fastmail, Proton, Zoho, GMX and other providers that let mail apps sign in with a password over IMAP and SMTP. Outlook.com and Microsoft 365 mailboxes cannot be connected. Mail is kept in an encrypted SQLite database on your computer. AI is optional, uses your own provider key, and sends requests straight from your computer to that provider. There is no Sortwren server.

It is in early development and has not been released.

## Requirements

- Node 26 (`nvm use` reads `.nvmrc`)
- pnpm 12
- Rust 1.98 or later
- The [Tauri 2 system packages](https://v2.tauri.app/start/prerequisites/) for your platform
- On Windows, [Strawberry Perl](https://strawberryperl.com/) on your `PATH`, which includes the assembler NASM. On Linux, Perl with its core modules, and `make`. They are needed to build OpenSSL

The app needs macOS 13.3 or later, Windows with the WebView2 runtime, or Linux with WebKitGTK 4.1 and a Secret Service such as GNOME Keyring or KWallet. The snap also needs xdg-desktop-portal.

## Run

```sh
pnpm install
pnpm app
```

`npm run app` works too. If `pnpm dev` is already running, the app uses it.

## Test

```sh
pnpm lint && pnpm typecheck && pnpm test
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

Tests use synthetic mail and never contact a mail server or an AI provider.

## Commits

Commit messages follow [Conventional Commits](https://www.conventionalcommits.org/), for example `fix: keep the draft when sending fails`. `pnpm install` sets up a [husky](https://typicode.github.io/husky/) hook that rejects other messages.

## Build

```sh
pnpm tauri build
```

Packages are written to `target/release/bundle`: a disk image on macOS and a `.deb` on Linux. They are not signed unless you set up signing. The build first makes the list of licences of other software (`pnpm notices`).

## Where things are

| Path                   | What it holds                                                              |
| ---------------------- | -------------------------------------------------------------------------- |
| `src/`                 | Vue interface                                                              |
| `src-tauri/`           | Desktop shell: commands, sync, outbox, credential store, app configuration |
| `crates/core`          | Data model, SQLite store, search, sorting rules, HTML sanitising           |
| `crates/mail`          | IMAP, SMTP, message parsing and building                                   |
| `crates/ai`            | AI provider requests and redaction                                         |
| `scripts/licences`     | The list of licences of other software in the app                          |
| `packaging/linux`      | Takes out of the `.deb` what Sortwren does not use, and makes the snap     |
| `packaging/windows`    | MSIX package for the Microsoft Store                                       |
| `docs/architecture.md` | How the parts fit together, and the rules that must hold                   |
| `docs/release.md`      | Signing, Store submission, rollback and smoke test                         |
| `docs/privacy.md`      | Privacy policy                                                             |
| `docs/privacy-details.md` | The details behind it: connections, AI providers, what stays after deleting |
| `brand/`               | Logo files and how to use them                                             |
| `PRODUCT.md`           | What Sortwren is for                                                       |

## Licence

[MIT](LICENSE), Copyright (c) 2026 Meet Godhani. The app also contains software by others. About lists it with its licences.
