# Tasks: licence notices

Status: proposed (2026-12-28), waiting for approval. The plan is in `plan.md`. Letters such as C2 refer to the spec.

Every task: tests first where there is logic, `pnpm lint` and `pnpm typecheck` pass, one or more commits by Conventional Commits, and no mention of the spec or these files.

## Phase 1: the list

- [ ] **1. Read licence expressions**
  - Reads `AND`, `OR`, `WITH`, brackets, and the old `/`. Chooses only accepted licences and never the GPL (N6).
  - An unknown licence or an unreadable expression stops with the package's name. `OFL-1.1` counts only for fonts.
  - Check: `node --test scripts/licences/`, with every expression found in the 367 packages.
- [ ] **2. Collect the Rust packages**
  - Packages per system from `cargo tree`, details from `cargo metadata`, for all four targets.
  - Finds texts deeper inside a package (N3), and copies them unchanged.
  - Lists build-only packages apart, so that a new one can be reported (C2).
  - Check: made-up packages in tests. The real run gives the same 367 on this computer.
- [ ] **3. Collect the interface packages**
  - Reads the reviewed names, their installed version, licence and text.
  - Check: tests with made-up packages. The real run gives the 9 packages, Inter, Tailwind, Vite, Rolldown and tslib.
- [ ] **4. Reviewed choices and copied texts**
  - `choices.json` answers for: 89 build-only packages, 17 packages without a file, 17 texts without a copyright line, SQLCipher and SQLite, OpenSSL, `futures-channel`, the WebView2 loader, and the Rust standard library.
  - Each copied text names its address and version (N4). Entries without any copyright line have the sentence from N5. MPL entries name their source (N7).
  - One search through all shipped sources for further texts in comments. Its result is noted in the commit message.
  - Microsoft's runtime is looked at again, and the answer recorded.
  - Check: every copied text compared with its source by checksum.
- [ ] **5. `pnpm licences`, and the check in CI**
  - Deletes the old list first. Writes `notices.json` and the text file with a fingerprint. Heading as in N1.
  - Stops for each reason in C2 that belongs to it, and lists all problems at once, each with what to do.
  - Compares Rust's version with the reviewed one and with both workflows.
  - A job in `ci.yml` makes the real list and looks for each part in the spec's table by its copyright line. It also runs the script's tests.
  - Check: a test per reason that fails when its check is taken out. Criteria 2 to 5 tried on the real list by taking away a text, a choice and a licence. A raised version without a reviewed choice passes.

**Checkpoint A:** the real list is complete. I report the numbers and anything unclear, such as Microsoft's runtime.

## Phase 2: the app

- [ ] **6. The build plugin**
  - Gives the list or the placeholder. In a release build by Tauri, a missing or old list stops the build (C4, criterion 6).
  - Stops for a script, helper, font or style without an entry (C2).
  - `beforeBuildCommand` runs `pnpm licences` first. `pnpm build`, `dev`, `test` and `typecheck` work without a list.
  - Check: cases in `tests/build.test.ts`, and a run with Tauri's variables and no list.
- [ ] **7. About as its own component**
  - The sentence from A1, Sortwren's own licence, and a link to the source code that opens in the browser. Loaded when opened, so the start script does not grow.
  - Check: tests in `tests/settings.test.ts`. Start script at most 293,845 bytes.
- [ ] **8. The list in the app**
  - Search by name, opening a text, going back with focus where it was. Plain text only (A4). A failed load and a development build are said plainly (A6).
  - Follows `DESIGN.md`. A long list scrolls smoothly.
  - Check: tests with a small made-up list, for search, opening, keyboard and failed load. Then in a real browser with the real list: light, dark, 900 by 600, keyboard alone (criterion 7). Screenshots for you.

**Checkpoint B:** screenshots and the size of the start script.

## Phase 3: the packages

- [ ] **9. The `.deb`**
  - Has `/usr/share/doc/sortwren/copyright` (P2), and not the media plugin or anything needed only by it (P4). Checksums and size are right.
  - Check: built here, installed, `dpkg --verify` is clean, the app starts on a virtual screen. Then once in CI on Ubuntu 22.04 through a temporary workflow, removed afterwards.
- [ ] **10. The other packages**
  - Remove the AppImage, the Store EXE and the website installer from the settings and from `release.yml`, with the Azure signing steps that only the installers used (P5).
  - The Windows job makes only the MSIX and keeps it with the workflow run. Where its conditions are not met, the release goes on and says so (P6).
  - The release has the text file beside the downloads, and `SHA256SUMS` covers it (P3).
  - The release workflow runs the `.deb` script and its checks.
  - Check: criterion 10 by reading the workflow. No mention of the AppImage or a Windows EXE is left except where the documents explain it.

**Checkpoint C:** the `.deb` results from here and from CI.

## Phase 4: finish

- [ ] **11. Documents**
  - `docs/release.md`: what is built, why three packages are gone, the free signing by the Store, version 1.0.0, making the repository public just before the first stable release, what to do when the check stops, what to look at when Tauri or Rust is updated. The Store section covers only the MSIX.
  - `docs/architecture.md`: where the list comes from. `CLAUDE.md`: `pnpm licences` and the layout. README, `PRODUCT.md` and `docs/privacy.md` where they name packages.
- [ ] **12. Final check**
  - All commands from the spec, and each success criterion with its evidence.
  - Review of the whole branch, and a search for mentions of the spec or task files.
  - Then I ask you before opening a pull request. You merge.
