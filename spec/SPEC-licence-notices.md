# Spec: Every build carries the licence notices of what it ships — V1

Status: approved by the owner on 2026-12-28, with the package set under Decisions

Module `licence-notices` in `spec/capability-map.md`. Covers risk 2 of the legal risk assessment. Written from `main` at `2750f47`, which holds `encrypted-store`.

## Objective

Anyone who has a copy of Sortwren can read, in the app and without a connection, which software by others is in it and under which licence. A release that lacks a notice is not built.

**Why.** Sortwren contains about 370 Rust packages, 9 interface packages, a font, and C code such as SQLCipher and OpenSSL. Nearly all of these licences allow free use on one condition: the copyright line and the licence text come with every copy. Today no build carries any of them. The person who publishes the app is the one who breaks that condition.

**For whom:** the owner, who publishes the builds; the authors of that software; and anyone who wants to know what is in the app.

This is not legal advice. The result can be shown to the lawyer who reviews the privacy policy.

## What was found

Checked on 27 December 2026 against the packages, the source of the build tools and the licence texts.

**1. The usual tools leave out the most important notices without saying so.** `cargo-about` printed a blank "Copyright (c) <year> <copyright holders>" for about 46 packages, lost the copyright line of SQLCipher's authors, and still reported success. `cargo-bundle-licenses` missed SQLCipher and OpenSSL completely.

**2. Some notices are in no list of packages:**

| Part | In which builds | Why it is missed |
|---|---|---|
| SQLCipher (BSD-3-Clause), with SQLite (public domain) | All | Counted as a build tool, though its code ends up in the app |
| OpenSSL (Apache-2.0) | Windows, Linux | The same. Its licence file has no copyright line, so the line comes from its source |
| Rust's standard library | All | Not a package. The copy that Homebrew installs lacks its notices. The official one lacks four parts: `addr2line`, `object`, `miniz_oxide` and `adler2` |
| Microsoft's WebView2 loader (BSD-3-Clause) | Windows | The package around it names only its own licence, and has no licence file |
| A queue by Dmitry Vyukov in `futures-channel` (BSD-2-Clause) | All | Only in a comment in the source |
| The font Inter (OFL-1.1) and Tailwind (MIT) | All | Not scripts, so the build tool's own list skips them |
| Helper code from Vite, Rolldown (MIT) and Microsoft's tslib (0BSD) | All | Added while building the interface, and skipped by the build tool's own list |

**3. Seventeen packages have no licence file.** For five the text is in their public source at the same version. For twelve, no copyright line exists anywhere. Another 17 have a licence text without a copyright line.

**4. Three packages are under the Mozilla licence** (`cssparser`, `dtoa-short`, `option-ext`). They may be part of an MIT app if the notice says where to get their source.

**5. Two of the builds contain far more than Sortwren:**

- **The AppImage** (Linux) packs in the system's browser engine and the libraries around it. In a comparable app those came from about 85 Ubuntu source packages. More than a third are under the LGPL, and one is under the GPL (JBIG-KIT). Notices are not enough for these: whoever hands out the file must also offer the matching source code. That is about 430 MB for all 85, and roughly half for the LGPL and GPL ones alone.
- **The Store EXE** (Windows, the fallback to the MSIX) contains Microsoft's WebView2 installer. Microsoft allows that only if users agree to terms that protect Microsoft. Nothing in the installer asks them to.

The `.deb`, the disk image and the MSIX do not have these problems. They use what the system has. The website installer for Windows does not have them either, but it adds the installer program NSIS and its plugins, which need notices of their own.

## Decisions

Made by the owner on 28 December 2026. The aim is a store package for Windows and for Linux, and free code signing for Windows.

| Package | Decision | Why |
|---|---|---|
| Disk image (macOS) | Built | |
| MSIX (Windows) | Built. The only Windows package | Microsoft signs it at no cost, but only for the Store |
| `.deb` (Linux) | Built | |
| Snap (Linux) | Next, with a spec of its own | See Deferred |
| AppImage (Linux) | No longer built | Each release would need 200 to 430 MB of matching source packages |
| Store EXE (Windows) | No longer built | It needs a paid certificate, and Microsoft's terms for the WebView2 installer that it contains |
| Website installer (Windows) | No longer built | It needs a paid certificate, or Windows may warn about it. The Store's signature does not cover it |

What this means:

- The Store takes an MSIX only from version 1.0.0, so there is no Windows package before that.
- The MSIX needs Windows 11, so Windows 10 has no package.
- The MSIX has not been tested on a real Windows 11 machine. That comes before the first submission.
- Fedora, Arch and others have no package until there is a Snap.

## Requirements

### N. The notices

- **N1.** One list for all systems. Each entry has the name, version, licence, the systems it is in, and the text. The heading says that not every part is in every version.
- **N2.** It names what ends up in the app and nothing that is only used to build or test it.
- **N3.** Texts are the authors' own, copied from the package at the version in use, including texts deeper inside a package. A filled-in template never replaces a text that exists.
- **N4.** Where the package has no text but its public source has, a copy is kept in this repository with its address and version.
- **N5.** Where no copyright line exists anywhere, the entry has the standard text, the authors if the package names any, its address, and the sentence "The package contains no copyright line." No year or name is made up. A package whose own text has no copyright line keeps that text and gets the same sentence.
- **N6.** Where a package offers a choice of licences, the entry says which one was chosen. The GPL is never chosen.
- **N7.** Packages under the Mozilla licence say where their exact source is.
- **N8.** Every part in the table under "What was found" is in the list.

### A. In the app

- **A1.** About says: "Sortwren is free and open-source software under the MIT licence. Copyright (c) 2026 Meet Godhani." Sortwren's own licence can be read there, and a link opens the source code at <https://github.com/mrgodhani/sortwren> in the browser.
- **A2.** About has a button "Licences of other software". It opens a list that can be searched by name. Opening an entry shows its text.
- **A3.** It works without a connection, by keyboard and with a screen reader, in light and dark, and at 900 by 600.
- **A4.** Texts are shown as plain text. Nothing in them is turned into a link or into HTML.
- **A5.** The list is loaded when it is opened. The script loaded at start grows by no more than 1 KB (292,845 bytes today).
- **A6.** If the list cannot be loaded, the app says so. A development build without the list says that it is a development build.

### P. In the packages

- **P1.** The list is inside the program itself, so every package has it, the MSIX included.
- **P2.** The `.deb` also has it as `/usr/share/doc/sortwren/copyright`, where Debian expects it.
- **P3.** Each release has it as a text file beside the downloads, so it can be read before installing.
- **P4.** The `.deb` contains no program of others that Sortwren does not use. Today Tauri always adds a media plugin with about 30 packages of its own, which are in none of our lists. Sortwren plays no media, so the plugin is removed after building, and the package's checksums and size are made again.
- **P5.** The AppImage, the Store EXE and the website installer are no longer built, neither by the release workflow nor by a plain `pnpm tauri build`. Their settings, and the signing steps that only they used, are removed. `docs/release.md` says why.
- **P6.** The MSIX is kept with the workflow run, for upload to the Store. It is not among the downloads of a release, because Windows does not install it before Microsoft has signed it. Where its conditions are not met, the release goes on without it and says so.

### C. The checks

- **C1.** The list is made anew by each release build. It is not kept in git, where nearly every update of a package would change it.
- **C2.** The build stops, naming the package and the reason, when:
  - a licence is not on the list of accepted ones, or cannot be read
  - a text is missing, or still has a blank such as `<year>`. The sample notice at the end of the Apache licence does not count, because it is part of that text
  - a package that is only used for building is new, and nobody has said whether its code ends up in the app
  - an interface package, font or style ends up in the app without an entry
  - a text kept in this repository belongs to a version no longer in use
  - the Rust that builds is not the version whose notices were reviewed, which is also the one in both workflows
  - a part from the table under "What was found" is missing

  All of these stop `pnpm licences`, except the one about interface packages, fonts and styles. That one stops `pnpm build`, because only then is it known what is in the interface. It compares with the reviewed choices, so it works without Rust. Scripts, helper code and fonts are checked in the built files, and styles by what our own style files import.
- **C3.** The same check runs on every pull request, so a problem shows when a package is added and not at the release. An update passes without any work, unless the package has a reviewed choice for its version or brings in something new. That is so for SQLCipher, OpenSSL, `futures-channel`, the packages without a licence file, and Rust itself.
- **C4.** An app built for release cannot contain the development placeholder or an old list. `pnpm licences` deletes the old list first, and the interface build stops if Tauri is making a release and there is no list.

**Accepted licences:** MIT, MIT-0, Apache-2.0 (also with the LLVM exception), BSD-2-Clause, BSD-3-Clause, 0BSD, ISC, Zlib, Unicode-3.0, Unicode-DFS-2016 (the older Unicode text), BSL-1.0, CC0-1.0, Unlicense, MPL-2.0, OFL-1.1 (fonts only). Anything else is a question for the owner.

For `sqlcipher-src` and `openssl-src`, a reviewed choice states the licences of the C code that is really built in, in place of what the package declares. `sqlcipher-src` also declares the WTFPL, for a part (libtomcrypt) that is not built in.

## Tech stack

Unchanged. A script in Node 26 without new packages reads the lists from `cargo tree`, `cargo metadata` and the installed interface packages. A trial version took under 3 seconds, and gave 183 different texts for the Rust packages. With the interface packages the list was about 390 KB, or 59 KB compressed. That trial still lacked the parts in the table above.

## Commands

```sh
pnpm licences           # make the list, or stop and say what is missing
node --test scripts/licences/   # tests of the script
pnpm build              # the interface alone, with a placeholder if there is no list
pnpm lint && pnpm typecheck && pnpm test:coverage
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
```

`pnpm tauri build` runs `pnpm licences` first. `pnpm dev`, `pnpm app`, the type check, the tests and `pnpm build` all work on a fresh checkout without the list. Only a release build needs the reviewed Rust version, also when it is made by hand.

## Project structure

```
scripts/licences/        → the script, its tests, the reviewed choices and the copied texts
src/components/settings/ → About as a component of its own, and the list
.github/workflows/       → the check on pull requests, and the steps for the packages
docs/release.md          → what is built, and what to do when the check stops
docs/architecture.md     → where the list comes from
```

The made list is ignored by git.

## Code style

The reviewed choices are data with a reason, not code:

```json
{
  "name": "futures-channel",
  "version": "0.3.34",
  "add": "texts/futures-channel-vyukov.txt",
  "why": "BSD-2-Clause text in src/mpsc/queue.rs, in no licence file"
}
```

Messages say what to do: "`example 1.2.0` has no licence text. Copy it from its public source into scripts/licences/texts and add it to choices.json." Otherwise the project's conventions apply.

## Testing strategy

- **The script:** made-up packages for each reason to stop in C2, for the choice between licences, and for texts deeper in a package. Each test fails if its check is taken out.
- **The real list:** the check on pull requests makes it and looks for each part in the table by its copyright line, not only by name. For SQLite, which has none, by the statement that it is in the public domain.
- **The interface:** the existing tests, which mount the whole app: About, search, opening a text, keyboard, a failed load. They use a small made-up list, so the result does not depend on what was made on that computer.
- **The packages:** the release workflow opens the `.deb` and checks P2 and P4. A trial build in CI does this once before the merge, because the release workflow runs only for a tag.
- Line coverage of the interface stays at 80% or more. It does not measure the script, whose tests are listed above.

## Boundaries

- **Always:** copy texts unchanged. Name the source and version of each copied text. Say so when something could not be checked.
- **Ask first:** a licence that is not on the list; a new dependency; building the AppImage or a Windows EXE again; naming a copyright holder where the package names none.
- **Never:** invent a copyright line; ignore a failed check to get a release out; load the list from the internet; use `v-html`.

## Success criteria

1. A release build's list has every part from the table under "What was found", with its own copyright line. SQLite has its public-domain statement instead.
2. The list has every Rust package that `cargo tree` counts for the app on macOS (both processors), Windows and Linux, without those that only run while building, and every interface package, helper, font and style that C2 finds.
3. No entry lacks a text, and none has a blank in place of a name or year, apart from the sample notice in the Apache licence.
4. Taking away any one text or reviewed choice stops `pnpm licences` or `pnpm build` with a message that names the package. The same goes for each other reason in C2.
5. A pull request that adds a package with an unknown licence fails in CI. One that only raises a version passes, unless the package has a reviewed choice for its version.
6. `pnpm tauri build` stops when the list cannot be made, and never packs the placeholder or an old list. Tested by running the interface build as Tauri does for a release, without a list.
7. In the app, with no connection, each text can be reached and read by keyboard alone, in light and dark, at 900 by 600.
8. The start script grows by no more than 1 KB.
9. The `.deb` has the file from P2 and not the plugin from P4. Its checksums are right after installing, and the app from it starts. Checked in the trial build.
10. The release workflow is set up to offer the disk image, the `.deb`, the text file and `SHA256SUMS`, to keep the MSIX for the Store when its conditions in `docs/release.md` are met, and to build nothing else. Checked by reading it, because it runs only for a tag.
11. All checks under Commands pass, in CI on all three systems.

## Risks

| Risk | Impact | What is done about it |
|---|---|---|
| A text hidden in a source file is missed, as the one in `futures-channel` nearly was | Low: one missing notice | One search through all sources now, and its result noted. It is not repeated automatically (see Deferred) |
| The check stops a release at a bad moment | Medium | C3 finds it on the pull request. The message says what to do |
| Later versions of the build tools add something new | Medium | Said in `docs/release.md`: look again when Tauri is updated. P4 is checked in every release |
| Linux users outside Debian and Ubuntu are left out | Medium for them | The Snap, under Deferred |
| Windows has one package, and it is untested on a real machine | High for Windows | The owner tests it before 1.0.0. The website installer can come back from the git history |
| Removing the plugin from the `.deb` breaks it | Low | Criterion 9 |

## Order of work

1. The script with its reviewed choices and copied texts, and its check on pull requests.
2. About and the list in the app.
3. The packages: `.deb`, release file, and removing the AppImage and both Windows installers.
4. Documents and a final check.

## Out of scope (deferred)

- **A Snap for the Snap Store.** The next piece of work. The browser engine should come from the shared GNOME snap, so that its source code duty is not ours; this is to be checked. A snap gets no access to the system's password store until the user connects it with a command, and Sortwren keeps the key to its database there. The list is inside the program, so a snap has it too.
- **Flathub.** Its rules bar AI-assisted content from the manifest, let reviewers reject an app over AI-generated code, and rarely admit very new projects.
- **AppImage and the Windows installers.** See Decisions.
- **The list when the mail cannot be opened.** Settings cannot be reached then. The text file beside the downloads covers it.
- **An automatic search for licence texts in source comments.** Too many false hits to be worth it now.
- **A list of parts in a standard format (SBOM).** Nobody asks for it yet.
- **A trademark search for the name.** Risk 8, still open.

## Not settled here

- **Microsoft's runtime library,** which is linked into the Windows app. Its licence text could not be fetched, so whether it asks for a notice is unchecked. This is looked at again during the work.

## Settled since

- **The repository becomes public with the first stable release** (owner, 28 December 2026). So About links to it. In a build from before that, the link leads to a page that GitHub says does not exist. `docs/release.md` gets the step: make the repository public just before publishing the release.
- **The logo's letters are Inter.** Compared on 28 December 2026: every point of the outlines matches Inter at weight 650 and 46 px, within 0.011 units of a 64-unit-high logo. The notice for Inter covers them.
