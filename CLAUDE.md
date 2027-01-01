# Deskpost

Desktop mail app: Tauri 2 (Rust), SQLite, Vue 3 with Pinia, Tailwind CSS 4, TypeScript. Versions up to 0.1.1 were released as Sortwren. There is no Deskpost server.

## Read before you change

| Change | Read |
|---|---|
| Rust, IPC, sync, storage, AI requests, agent access | `docs/architecture.md` |
| Anything visible | `DESIGN.md` |
| Features, user-facing wording, claims about other apps | `PRODUCT.md` |
| Signing, packaging, updates, release | `docs/release.md` |
| Any code | `CONSTRAINTS.md`: the performance budgets and the rules for tests. Never weaken it to make a change pass |
| What is stored, sent, connected to or erased | `docs/privacy.md` and `docs/privacy-details.md`. They promise to change before the app does: update them, with their date, in the same change |

## Commands

Node 26 (`.nvmrc`), pnpm 12, Rust 1.98 or later.

```sh
pnpm dev                # interface in a browser, on sample mail (no Rust); /#welcome plays first run, /#agent=<scenario> an agent
pnpm app                # the desktop app
pnpm lint && pnpm typecheck && pnpm test
pnpm test:coverage      # what CI runs; line coverage must stay at 80% or more
pnpm build
pnpm check:size         # the budget for the size of the built interface, after pnpm build. CI runs it
pnpm check:speed        # the budgets for the mail database, in a release build. CI runs it
pnpm notices            # the list of licences of other software; needs the exact Rust in choices.json. CI runs it
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
node --test --experimental-test-coverage --test-coverage-lines=80 .github/scripts/   # the release scripts
```

- Run one test file with `pnpm test tests/mail.test.ts`, one crate with `cargo test -p deskpost-core`.
- Tauri embeds `dist/` at compile time. If it is missing, run `pnpm build` or add a placeholder `dist/index.html` before building Rust.
- After an intended change to an AI request body, record the snapshots again with `DESKPOST_WRITE_SNAPSHOTS=1 cargo test -p deskpost-ai` and read the diff.
- The sample mailbox shows what the app really does. After changing `src/lib/sample/mail.json`, the sorter, the AI instructions or the provider facts, record `src/lib/sample/facts.json` again with the same command.
- It also does what the store does. After changing `mail.json`, `src/lib/sample/steps.json`, or what the store answers about lists, actions, undo, categories, rules or drafts, record `src/lib/sample/played.json` again with `DESKPOST_WRITE_SNAPSHOTS=1 cargo test -p deskpost-core --test sample`, then `pnpm format`. Read the diff, and make `tests/samplestore.test.ts` pass by changing the sample.
- It also plays agents (`/#agent=changed`; the scenarios are in `src/lib/sample/agent.ts`). After changing an agent tool, its description, a refusal text, a limit or `mail.json`, record `src/lib/sample/agent.json` and `src-tauri/src/agents/helper.json` again with `DESKPOST_WRITE_SNAPSHOTS=1 cargo test -p deskpost agents`, then `pnpm format`.
- It also shows the app's own mail providers and sign-in errors. After changing `presets.rs` or `errors.rs` in `crates/mail/src`, record them again with `DESKPOST_WRITE_SNAPSHOTS=1 cargo test -p deskpost-mail`.

## Layout

- `crates/core`: model, store, search, sorting rules, HTML sanitising. No network. `src/store/agents/` has agents' access, limits and the list of what they did.
- `crates/mail`: provider presets, IMAP, SMTP, message parsing and building, one-click unsubscribe, remote images.
- `crates/ai`: provider requests and redaction, also of what an agent is given (`for_agent`).
- `src-tauri`: commands, credential store, sync, outbox, AI consent gate, updates. `src/agents/` is agent access: listener, gate, the eight tools. `src/bin/deskpost-mcp.rs` is the helper an agent starts. `tests/` starts that helper as a program; Cargo gives its path only to tests there.
- `src`: Vue interface. Makes no network requests of its own.
- `scripts/licences`: makes the list of licences. `choices.json` has what a person decided. When it stops, see `docs/release.md`. Its tests run with `node --test scripts/licences/`, not with `pnpm test`.
- `.github/scripts`: prepare, tag, check, draft and verify a release, see `docs/release.md`. Each script has its test beside it, which `pnpm test` does not run. Prettier skips this folder, so keep its style by hand.
- `CHANGELOG.md`: the notes of each release, for users. `pnpm release:prepare` writes them from the commits, so leave the file alone in other changes. The title of each `feat`, `fix` and `perf` pull request becomes a public line there: write it for users.
- `tests`: interface tests. Rust tests sit in `crates/*/tests` and `src/tests` folders.

## Rules that must hold

`docs/architecture.md` has the full list. The ones easiest to break:

- Secrets stay in the OS credential store and in `Secret` values. In the Linux snap they stay in a file encrypted with a secret from the system (`keyfile.rs`). Never in SQLite, logs, errors or command results.
- The email `<iframe>` never gets `allow-scripts` or `allow-same-origin`. No `v-html`.
- Deskpost's own AI sends only the bytes the user previewed; per-account automatic sorting is the one exception. Its output never sends, deletes or moves mail.
- An agent the user added is the other exception: it reads without a preview and organises mail (rule 11 in `docs/architecture.md`). The easiest parts to break:
  - An agent's key is shown once, in the result of `agent_add` or `agent_key_renew`. Everywhere else only its SHA-256.
  - What no agent can do is constant: send, delete for good, unsubscribe, load images, open links, touch Junk, attachments' content, Bcc, a reply's recipients, the user's drafts, settings. A new tool, argument, action or level needs the owner.
  - Every text for an agent passes `deskpost_ai::for_agent` whole, and is cut afterwards. Filter by access, Junk and "lets someone in" in the query, before paging.
  - The entry in the list of what agents did is committed before the answer leaves.
  - Tools are never Tauri commands, and the app installs no logger: `rmcp` would write whole answers to it.
  - Gate, protocol and tools compile only under `cfg(any(unix, test))`; nothing listens on Windows or in the store packages.
  - No text says that sign-in mail or sensitive details are never handed over, what an agent's company does with mail, or "the only".
- The provider privacy controls of Deskpost's own AI are constants, and so are an agent's limits (`AGENT_LIMITS`). Do not turn them into settings.
- The names that people's data and updates hang on never change: the identifier, `SERVICE` in `vault.rs`, the update address, the helper `deskpost-mcp`, its variable and the start of an agent's key. `tests/names.test.ts` has them. The app was called Sortwren up to 0.1.1, and nothing reads its data.
- An update is installed only with a signature from our key that names its version. Nothing is checked automatically before the user agreed. A change to the updater, its plugin, address, key or signing needs a new rehearsal (`docs/release.md`).
- TLS is always verified. Only `Loopback`, for a mail bridge on the same computer, relaxes the certificate check.
- Add only libraries under permissive licences, such as MIT, Apache-2.0, BSD or ISC. No copyleft (GPL, LGPL, AGPL, MPL and the like), and none that limit use, such as non-commercial or source-available terms. Check the licence, also of what a library brings along, before you add it. `pnpm notices` stops at any other licence in the app; never accept one there without asking the owner. The few exceptions, with their reasons, are in `choices.json` as `also`.

## Changes that span several files

- **Model type:** `crates/core/src/model.rs` and `src/lib/types.ts`.
- **New command:** `src-tauri/src/commands.rs`, the handler in `src-tauri/src/lib.rs`, `COMMANDS` in `src-tauri/build.rs`, `src-tauri/capabilities/main.json`, then `Backend` in `src/lib/api.ts` with both implementations (`src/lib/desktop.ts`, `src/lib/sample/backend.ts`). Commit the generated file in `src-tauri/permissions/autogenerated/`. Commands stay thin; the work goes in `Core` (`src-tauri/src/state.rs`).
- **Database change:** add a new numbered `.sql` file to `MIGRATIONS` in `crates/core/src/store/mod.rs`. Never edit one that is on `main`: a database that already has it skips the change.
- **New user action:** `src/lib/commands.ts` first, so toolbar, palette and shortcut sheet agree. One that is done with conversations also goes in `CONVERSATION_COMMANDS` there and in `offers` in `src/stores/actions.ts`, which says when it is offered, its name for the present state and what it does. The toolbar, selection bar, row menu, keys and palette only show that.
- **Where mail can go:** `crates/core/src/store/moves.rs`, for the actions and for `ThreadSummary.can`. The interface asks (`can`, `Applied.changed`, `listed`) and never works it out from the name of the open list.
- **What agents are kept from:** `Verdict` in `crates/ai/src/verdict.rs`, with `sensitive.rs`, `redact.rs` and `unseen.rs`. A test fails when one of the four changes: raise `RECOGNISERS` if any mail could be told otherwise, then write down the new digests.

## Conventions

- Prettier: no semicolons, single quotes, 100 columns. `pnpm format` applies it.
- Colours come from semantic utilities (`bg-surface`, `text-ink-2`, `border-line`), never raw hex. Check light and dark.
- Target WCAG 2.2 AA: full keyboard use, visible focus, reduced motion.
- Interface tests mount the whole app on the sample mailbox (`start()` in `tests/helpers.ts`) and find controls by name (`control()`). For a change made on another device use `elsewhere()`.
- Most commands do not announce `mail-changed`, so the Pinia store that called one loads again what it needs. Only removing an account and the user's Undo of an agent's change do.
- Tests use synthetic mail and never contact a mail server, an AI provider or GitHub.
- Commits follow Conventional Commits; a husky hook rejects others.
