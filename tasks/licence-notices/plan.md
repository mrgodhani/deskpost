# Plan: licence notices

Status: proposed (2026-12-28), waiting for approval. Follows `spec/SPEC-licence-notices.md`. Tasks are in `todo.md`.

The code goes on `feat/licence-notices`, from `main`. One pull request, opened only after the owner agrees. The owner merges.

## Approach

**1. One script makes the list.** `pnpm licences` runs `scripts/licences/make.mjs`:

1. Delete the old list.
2. Read the Rust packages from `cargo tree` for four targets (macOS arm64 and x86_64, Windows, Linux) and their folders from `cargo metadata`. Leave out proc macros and build tools. A build tool that is not in the reviewed choices stops the script.
3. Read the interface packages, Rust's own notices from the toolchain, and the reviewed parts that are in no list.
4. Choose a licence, collect the texts, check them, and report every problem at once.
5. Write `generated/licences.json` for the app and `generated/licences.txt` for the `.deb` and the release. Git ignores `generated/`.

The reading of files and commands is kept apart from the decisions, so the decisions can be tested with made-up packages.

**2. The interface build checks its own contents.** A Vite plugin in `scripts/licences/`, next to `noSampleMail` in `vite.config.ts`:

- It serves the list as a module that is loaded only when the list is opened. Without a list it serves a marked placeholder.
- It compares the packages, helper code and fonts in the built files, and the imports of our own style files, with the reviewed choices.
- It stops when Tauri makes a release and there is no list. It tells a release by the `TAURI_ENV_` variables that Tauri sets. Task 7 checks which of them differ between a release and a debug build.

`beforeBuildCommand` becomes `pnpm licences && pnpm build`.

**3. About becomes a component of its own**, loaded when needed as `AiProviders.vue` is. No new command and no change in Rust: the list is part of the interface, which Tauri puts inside the program.

**4. The packages.**

- `bundle.targets` becomes `app`, `dmg` and `deb`. `tauri.microsoftstore.conf.json` and the NSIS and WebView2 settings go.
- Tauri's own `deb.files` setting puts the text in `/usr/share/doc/sortwren/copyright`.
- A script takes the media plugin out of the `.deb` and makes its checksums and size again. It stops if the plugin is not where it is expected, or if another unknown program is there.
- The Windows job makes the MSIX only. The Azure signing steps and secrets go from the workflow and `docs/release.md`. `signing-secrets.sh` stays, because macOS uses it.

## Two details to know when approving

- **The MSIX is not attached to the GitHub release.** Windows does not install it before Microsoft has signed it. It stays with the workflow run, from where the owner uploads it to Partner Center.
- **A release before 1.0.0 has no Windows file.** The workflow says so and goes on with macOS and Linux.

## What was checked for this plan

- `cargo tree` gives 434 lines for the four targets together, our own packages and proc macros included.
- `sqlcipher-src` appears only as a build dependency, as the spec says.
- The Dmitry Vyukov notice is in `futures-channel` 0.3.34, `src/mpsc/queue.rs`.
- The installed Rust 1.100.1, the version in both workflows, has `COPYRIGHT-library.html`.
- The Tauri tool in use contains the code that adds the media plugin. What it puts in the `.deb` is looked at in task 11.
- This machine has the libraries to build the `.deb`, so P2 and P4 can be tried before CI.

## Risks of the work

| Risk | What is done |
|---|---|
| Texts for five packages must come from their public source, and some hosts may be blocked here | Reported to the owner by name. No text is made up |
| Rust's notices are HTML, and the app shows plain text | The script turns them into text, and a test looks for known copyright lines |
| The list has about 400 entries | `@tanstack/vue-virtual`, already in use, if the plain list is slow |
| The MSIX and disk image cannot be tried here | CI packs a test MSIX on Windows. The owner tests on real machines |
| Licence terms are misread | Every reviewed choice has a reason, and doubtful ones go to the owner |

## Still open, not blocking

- Whether Microsoft's runtime library asks for a notice. Looked at in task 5 and reported.
- Whether the logo was drawn from the font Inter. Only the owner knows.
