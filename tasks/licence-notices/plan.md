# Plan: licence notices

Status: proposed (2026-12-28), waiting for approval

Implements `spec/SPEC-licence-notices.md`. The tasks are in `todo.md`. Code goes on `feat/licence-notices`, from `main` at `2750f47`.

## Checked before planning

Run in this repository on 28 December 2026.

| Question | Result |
|---|---|
| Do the package counts hold? | Yes. 367 Rust packages from others ship across the four targets, 17 of them without a licence file |
| Can one computer list the packages of all systems? | Yes. `cargo tree --target` works for macOS, Windows and Linux from Linux |
| Which packages only run while building? | 89. Each needs a reviewed answer: does its code end up in the app? For `sqlcipher-src` and `openssl-src` it does |
| Does the start script still have 292,845 bytes? | Yes, rounded: the build reports 292.84 kB |
| Does Tauri's bundler contain the media plugin? | Yes, its program names `gst-plugin-tauri`. What the `.deb` really holds is checked in task 9 |
| Does `node --test scripts/licences/` work on Node 26? | Yes |
| Does Microsoft's runtime end up in the Windows app? | Very likely. `tauri-build` calls `static_vcruntime`, which links it in |

## Decisions

**1. The list is a git-ignored folder, `/licences/`.** It holds `notices.json` for the app and `Sortwren-licences.txt` for the `.deb` and the release.

**2. The list records what it was made from.** It has a fingerprint of `Cargo.lock`, `pnpm-lock.yaml`, the reviewed choices and the copied texts. A release build of the interface stops if the fingerprint differs, so an old list cannot get in (C4) even if someone runs the steps by hand.

**3. The app loads the list through a Vite plugin.** `import('virtual:licences')` gives the made list, or a marked placeholder. This gives a separate script that is loaded when opened (A5), needs no network request and no new command in Rust, and is embedded in the program by Tauri (P1). Tauri sets `TAURI_ENV_*` for the interface build and leaves out `TAURI_ENV_DEBUG` for a release. The plugin uses that to refuse the placeholder.

**4. Interface packages are checked in the build, by name.** The same plugin compares scripts, helper code, fonts and style imports with `choices.json`. It needs no Rust. Names only, so an update passes.

**5. The Rust standard library's notices are copied into the repository.** Rust's own file cannot be used as it is: it also names tools that are not in the app (such as `clap` and `env_logger`), lacks four parts, and is missing with Homebrew. The copies belong to Rust 1.100.1. Another version stops `pnpm licences`, and so does a workflow with another version.

**6. The `.deb` is corrected by a script after Tauri has built it.** Tauri adds the copyright file through its `files` setting. The script takes out the plugin, makes the checksums and size again, and stops if the plugin is not where it was expected.

**7. Windows gets only the MSIX.** The owner decided this on 28 December 2026. `bundle.targets` becomes `app`, `dmg` and `deb`. `tauri.microsoftstore.conf.json`, the NSIS and WebView2 settings, and the Azure signing steps go. `signing-secrets.sh` stays, because macOS uses it.

- The MSIX is not among the downloads of a release, because Windows does not install it before Microsoft has signed it. It stays with the workflow run, and the owner uploads it to Partner Center.
- The Store takes nothing below 1.0.0. An earlier release has no Windows file. The workflow says so and goes on with macOS and Linux.

**8. No new packages.** The script reads licence expressions itself, including the old form `MIT/Apache-2.0`. What it cannot read stops it.

## Files

```
scripts/licences/make.mjs       → `pnpm licences`: collect, check, write
scripts/licences/rust.mjs       → packages from cargo, per system
scripts/licences/npm.mjs        → interface packages
scripts/licences/expression.mjs → licence expressions, and the choice between them
scripts/licences/check.mjs      → the reasons to stop
scripts/licences/vite.mjs       → the Vite plugin
scripts/licences/choices.json   → reviewed choices, each with a reason
scripts/licences/texts/         → copied texts, each with its address and version
scripts/licences/*.test.mjs
src/components/settings/About.vue, Licences.vue
packaging/linux/clean-deb.sh
```

## Order

```
1 expressions ─┐
2 Rust list ───┼─ 4 texts and choices ─ 5 pnpm licences, CI ─ 6 build plugin ─ 7 About ─ 8 list in the app
3 interface ───┘                                                    │
                                                                    └─ 9 deb ─ 10 other packages ─ 11 documents ─ 12 final check
```

Checkpoints: after task 5 (the real list is complete), task 8 (the app) and task 10 (the packages). I report at each one and go on unless you stop me.

## Risks

| Risk | What is done about it |
|---|---|
| The review of the 89 build packages misses code that ends up in the app | Each gets a reason in `choices.json`. Packages that generate code are looked at in their source, not only by name |
| The `.deb` differs between Ubuntu 24.04 here and 22.04 in the release | Built here first, then once in CI on 22.04 |
| The trial build needs a run in CI before the merge, but there is no pull request yet | A temporary workflow on `feat/licence-notices`, removed in a later commit. It needs a push, not a pull request. If GitHub refuses the workflow file, I ask you |
| Windows and macOS packages cannot be built here | CI on the pull request compiles both, and the release workflow is checked by reading it (criterion 10). CI already packs a test MSIX. The owner tests the real one on Windows 11 |
| Sites with licence texts are blocked in this environment | `learn.microsoft.com` was, in one session. If a text cannot be fetched from an official place, I stop and ask, and never write it from memory |

## Answered

- **Logo.** Its letters are Inter, checked against the font. The notice for Inter covers them.
- **Source code.** The repository becomes public with the first stable release, so About links to it.

## Still open, not blocking

- **Microsoft's runtime.** If its terms ask for a notice, or cannot be read from here, task 4 comes back with what was found.

## For the owner, outside this work

- Open the free Microsoft developer account at <https://storedeveloper.microsoft.com> and reserve the name.
- Set the publisher name and the three `MSIX_` variables.
- Test the MSIX on a real Windows 11 machine before 1.0.0.
- Before making the repository public, decide what to do with branches and history that were written as private, this branch included.

The Snap for Linux is the next piece of work, with a spec of its own.
