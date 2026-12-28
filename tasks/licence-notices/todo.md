# Tasks: licence notices

Each task ends with its checks passing and one commit, unless it says otherwise. Codes such as N5 refer to the spec. Neither those codes nor these files are named in code, tests, commits or the pull request.

## Phase 1: the list

- [ ] **1. Decide on licences.** Read licence expressions, choose between offers, never the GPL, refuse what is not accepted. (N6, C2)
  - Done when: tests cover `OR`, `AND`, `WITH`, the old `/` form, an unknown and an unreadable licence.
  - Files: `scripts/licences/licence.mjs`, its test
- [ ] **2. Read the packages.** Rust packages per system, without proc macros and build tools, and the interface packages. (N1, N2)
  - Done when: a new build tool without a reviewed choice stops it, and each entry knows its systems.
  - Files: `scripts/licences/packages.mjs`, its test
- [ ] **3. Collect and check the texts.** Also from deeper folders. Blanks, missing texts and missing copyright lines. (N3, N5, C2)
  - Done when: `<year>` stops it, the sample notice in the Apache licence does not, and texts are copied unchanged.
  - Files: `scripts/licences/texts.mjs`, its test
- [ ] **4. Put it together as `pnpm licences`.** Reviewed choices, all problems reported at once, old list deleted first. (C1, C2, C4)
  - Done when: each reason to stop has a test that fails without its check. The real run stops and names what is still missing.
  - Files: `scripts/licences/make.mjs`, `choices.json`, `package.json`, `.gitignore`
- [ ] **5. Review the real packages.** SQLCipher, SQLite, OpenSSL, Rust and its four missing parts, the WebView2 loader, `futures-channel`, the font, Tailwind, the helper code, the packages without a text, the Mozilla ones. One search through all sources for texts in comments. (N3 to N8)
  - Done when: `pnpm licences` passes, and each part is found by its copyright line, or for SQLite by its public-domain statement.
  - Files: `scripts/licences/choices.json`, `scripts/licences/texts/`
- [ ] **6. Check it on pull requests.** A CI job runs the script's tests and `pnpm licences`. (C3)
  - Done when: a made-up package with an unknown licence stops it in a local trial.
  - Files: `.github/workflows/ci.yml`

**Checkpoint 1:** report the number of entries, what was reviewed by hand, and anything doubtful, before going on.

## Phase 2: in the app

- [ ] **7. Bring the list into the interface build.** (A5, A6, C2, C4)
  - Done when: a build stops for a package, font or style without an entry, and for a release without a list. `pnpm build` on a fresh checkout works.
  - Files: `scripts/licences/vite.mjs`, `vite.config.ts`, `src-tauri/tauri.conf.json`, `tests/build.test.ts`
- [ ] **8. About as its own component**, with Sortwren's licence. Read `DESIGN.md` first. (A1)
  - Files: `src/components/settings/About.vue`, `SettingsView.vue`, `tests/settings.test.ts`
- [ ] **9. The list in the app.** Search by name, open a text, a failed load, a development build. (A2 to A6)
  - Done when: tests with a small made-up list cover each of these and the keyboard. No `v-html`, no links made from texts.
  - Files: `src/components/settings/Licences.vue`, `tests/licences.test.ts`
- [ ] **10. Look at it in a browser.** Light, dark, 900 by 600, keyboard alone, reduced motion. Measure the start script against 292,845 bytes. (A3, A5)
  - Done when: it grows by no more than 1 KB. A short video goes to the owner. No commit unless something is fixed.

**Checkpoint 2:** show the owner the screen before going on.

## Phase 3: the packages

- [ ] **11. The `.deb`.** The copyright file, and the media plugin taken out. (P2, P4)
  - Done when: a `.deb` built here has the file, not the plugin, and right checksums, and the app from it starts.
  - Files: `src-tauri/tauri.conf.json`, `packaging/linux/`
- [ ] **12. Stop building the AppImage and both Windows installers.** (P5, P6)
  - Done when: no setting, workflow step or secret for them is left, and the MSIX steps still work without signing secrets.
  - Files: `src-tauri/tauri.conf.json`, `src-tauri/tauri.microsoftstore.conf.json` (removed), `.github/workflows/release.yml`, `packaging/windows/AppxManifest.template.xml` (a comment)
- [ ] **13. The release files.** The text file and `SHA256SUMS` beside the downloads, the `.deb` checked in the workflow, the MSIX kept with the run. (P3, P6)
  - Files: `.github/workflows/release.yml`

## Phase 4: documents and the final check

- [ ] **14. Documents.** What is built and why, free Store signing, version 1.0.0, what to do when the check stops, looking again when Tauri is updated, where the list comes from.
  - Files: `docs/release.md`, `docs/architecture.md`, `docs/privacy.md` (it names the website installer), `PRODUCT.md`, `README.md`, `CLAUDE.md` (the new command)
- [ ] **15. Final check.** Every success criterion, one by one, and all commands in the spec. A review of the whole change.
  - Done when: each criterion is listed as met, or as not checked with the reason.

**Checkpoint 3:** ask the owner before opening the pull request.

- [ ] **16. Trial build in CI.** After the pull request is open, a temporary job builds and opens the `.deb` once. It is removed again before the merge.

## For the owner, outside this work

- [ ] Open the free Microsoft developer account at <https://storedeveloper.microsoft.com> and reserve the name.
- [ ] Set the publisher name and the three `MSIX_` variables.
- [ ] Test the MSIX on a real Windows 11 machine before 1.0.0.
- [ ] Say whether the logo was drawn from the font Inter.
