# Releasing Deskpost

Merging the pull request of a release makes its version tag, and the tag builds a draft release in GitHub Actions. Nothing is public until you publish the draft. External facts below were checked on 26 December 2026.

## In short

For a normal release, once GitHub is set up. Each step is explained under "Make a release".

1. **Prepare.** On an up-to-date `main` with CI green, run `pnpm release:prepare`. It works out the version, writes the notes from the commits and opens a pull request.
2. **Read the notes** in that pull request. They become public as they are. Merge nothing else until it is merged.
3. **Merge it.** When CI has passed on `main`, GitHub makes the tag and starts the workflow "Release".
4. **Approve twice** under Actions: `release` signs the Mac app, `update-key` signs the update. The result is a draft that only you can see.
5. **Test the draft.** Read the AI providers' training terms again, check the files and do the smoke test.
6. **Publish** the draft as the latest release, then run `pnpm release:published v1.2.0`.
7. **Try the update** on a Mac that has the previous release. Not for the first release as Deskpost, see "The first release as Deskpost".

What ends up in the notes depends on the title of each pull request:

| Title                              | In the notes under         | Next version, from 0.4.2 | From 1.4.2 |
| ---------------------------------- | -------------------------- | ------------------------ | ---------- |
| `feat: ...`                        | New                        | 0.5.0                    | 1.5.0      |
| `fix: ...`                         | Fixed                      | 0.4.3                    | 1.4.3      |
| `perf: ...`                        | Faster                     | 0.4.3                    | 1.4.3      |
| `feat!: ...`, or any other with `!` | Changes you need to act on | 0.5.0                    | 2.0.0      |
| `docs:`, `test:`, `ci:` and others | Not in the notes           | No release by itself     | The same   |

When something goes wrong:

| What you see                                      | What to do                                                                                     |
| ------------------------------------------------- | ---------------------------------------------------------------------------------------------- |
| Something else was merged before the release      | Close the pull request, delete its branch and prepare again                                    |
| Merged, but no release started                    | Open the CI run of that commit on `main`. "Re-run failed jobs" goes on where it stopped        |
| The job "Start the release" cannot make the tag   | Run the commands that it prints. They tag the right commit                                     |
| A job of the workflow "Release" failed            | Run the failed jobs again. If the code is the cause, see "A tag that failed or was not published" |
| A published version is bad                        | See "Rollback". Never move a tag or use its number again                                       |

## What is built

| Platform               | File                                      | Needs                                               |
| ---------------------- | ----------------------------------------- | --------------------------------------------------- |
| macOS 13.3 or later    | `Deskpost_<version>_universal.dmg`        | Developer ID certificate and notarisation           |
| macOS, for updates     | `Deskpost_<version>_universal.app.tar.gz` | The same, and the update key. It holds the same app |
| Windows 11, Store only | `Deskpost_<version>.0_x64.msix`           | Partner Center identity, and version 1.0.0 or later |
| Linux (Debian, Ubuntu) | `.deb`                                    | Nothing                                             |
| Linux, Snap Store only | `deskpost_<version>_amd64.snap`           | Ubuntu account and the name `deskpost`              |
| macOS and `.deb`       | `latest.json`, which announces an update  | The update key. Only in a stable release            |
| All, to read           | `Deskpost-licences.txt`                   | Nothing. See "Licences of other software"           |

Not built, since 28 December 2026:

- **AppImage.** It would carry about a hundred system libraries, and each release would need 200 to 430 MB of matching source packages beside it.
- **Windows website installer and Store EXE.** Both need a paid certificate, and the Store EXE also contains Microsoft's WebView2 installer, which has terms of its own. The Store signs the MSIX at no cost. That signature does not cover other files.

So there is no Windows package before 1.0.0 and none for Windows 10. Both installers can come back from the git history.

macOS 13.3 is the minimum because it is the first version whose built-in WebKit matches Safari 16.4, which the styles need. Updating Safari on an older macOS does not guarantee that other apps get the newer WebKit.

**Agent access** needs a second program, the helper `deskpost-mcp`, which an agent starts. Two packages carry it: the Mac app, as `Contents/MacOS/deskpost-mcp`, and the `.deb`, as `/usr/bin/deskpost-mcp`. The snap and the MSIX do not carry it, and Deskpost does not listen for agents there. Settings › Agents says so in one line. The snap would need a reviewed new permission and a second app entry, the MSIX an execution alias, and neither has been tried.

## What only the owner can do

- [x] **Publisher name.** `bundle.publisher` in `src-tauri/tauri.conf.json` is "Meet Godhani", exactly the name in the Apple certificate, so that all systems show the same one. macOS shows the name in the certificate and does not read this value. It must differ from "Deskpost", or the Store rejects it. The release workflow checks that.
- [ ] **Privacy policy.** A lawyer has reviewed `docs/privacy.md`. Host it at a public HTTPS address. The Microsoft Store needs the link.
- [ ] **Apple.** Join the Apple Developer Program (US$99 a year). The Account Holder must create the Developer ID Application certificate.
- [ ] **Partner Center.** Open an account at <https://storedeveloper.microsoft.com>. There is no registration fee. An individual account cannot be changed to a company account later. Microsoft directs freelancers and developers distributing in the course of a trade to a company account. Reserve the name "Deskpost".
- [ ] **Legal reading of the Gemini terms.** They allow only paid services for users in the EEA, Switzerland and the UK, describe the API as "not for consumer use", and bar apps likely to be used by under-18s. Whether that covers an app where each user brings a key is not stated. The app asks each user to confirm billing, their age and use for work, and treats private mail as consumer use. Ask whether that reading is right.
- [ ] **The providers' training terms.** Read them again before each release, as they change: the pages linked in `crates/ai/src/describe.rs`. If a condition changes, a migration has to ask everyone again.
- [ ] **Microsoft's runtime.** The Windows program contains Microsoft's C runtime. The Visual Studio 2026 terms for it ask for no notice. They do ask that users agree to terms that protect it as much as Microsoft's own, and that you cover claims against Microsoft over your app. Ask the lawyer whether the Store's standard terms for users are enough.
- [x] **Public repository.** It is public since 28 December 2026, with a new history, until now under the name `sortwren`. About links to it. The approval gate below needs it to be public.
- [ ] **New name of the repository.** Before the first release as Deskpost, rename it on GitHub from `sortwren` to `deskpost`, and check that <https://github.com/mrgodhani/deskpost> opens. Set the variable `SUPPORT_EMAIL` to support@deskpost.email. Then run `git remote set-url origin` with the new address on your computer. Never make a new repository with the old name: GitHub would stop leading the old links to the new one.
- [ ] **Updates.** Before `v0.1.0`: make the update key, do the rehearsal, and put the changed privacy pages on the website. In that order, see "The update key" and "Rehearsal of an update".
- [ ] **Download site.** Still undecided in `PRODUCT.md`. The app is free and under the MIT licence (`LICENSE`).

## Set up GitHub

### The approval gate

With it, no signing secret is used before you approve the run, and a version tag never moves. Set it up before the first signed build, in this order:

1. Keep the repository **public**. On a personal plan, GitHub asks for approval only in public repositories.
2. Under Settings > Environments, create `release` and `update-key`. GitHub creates a missing environment without protection as soon as a run names it, so check every setting, also if it exists already:
   - Required reviewers: you.
   - Prevent self-review: **off**, or you cannot approve your own run.
   - Allow administrators to bypass configured protection rules: **off**.
   - Deployment branches and tags: only selected ones, with one rule for **tags** named `v*`, and none for branches.
3. Put secrets only into these environments, never into the repository. `release` gets the Apple secrets, and `update-key` gets the update key. Both are described below.
4. Under Settings > Rules > Rulesets, add a **tag** ruleset for `v*` that restricts updates and deletions, with no bypass. It must not restrict creations: the job `release` in CI makes the tag after a merge, and GitHub's own token cannot bypass a ruleset here. So whoever can merge to `main` can start a release, and so could a workflow that may write. Neither can sign without your approval.

The job `check` stops a stable tag if the repository is private or is not the one where the app looks for updates, or if an environment that the workflow uses is missing, has no reviewer or allows more than `v*` tags. For a pre-release it only warns. It also warns if administrators can bypass the approval. It does not look at the ruleset. It catches a forgotten setting, not an attacker: the reviewer and the ruleset are the real protection.

### Secrets

Add these **secrets** to the environment `release`, never to the repository, where every job could read them. They are for macOS. Set all or none:

- With all, the app and the disk image are signed, notarised and checked.
- With none, a stable tag fails. A pre-release, such as `v1.2.0-rc.1`, goes on with a warning. It gives one disk image named `-unsigned` and no update archive.
- With some, every tag fails.

| Secret                              | Value                                                                       |
| ----------------------------------- | --------------------------------------------------------------------------- |
| `APPLE_CERTIFICATE`                 | The exported `.p12`, see below, in base64: `openssl base64 -A -in cert.p12` |
| `APPLE_CERTIFICATE_PASSWORD`        | Password of the `.p12`                                                      |
| `APPLE_SIGNING_IDENTITY`            | The full name of the certificate: `Developer ID Application: Name (TEAMID)` |
| `APPLE_API_ISSUER`, `APPLE_API_KEY` | Issuer ID and key ID of a **team** key for the App Store Connect API        |
| `APPLE_API_KEY_BASE64`              | The key's `.p8` file, base64. Apple lets you download it once               |

The run also needs your Team ID as the variable `APPLE_TEAM_ID` of the **repository**. It compares the certificate and the finished files with it. It is not secret, as anyone can read it in a signed app.

To export the certificate:

1. Open Keychain Access and choose the keychain "login" and the tab "My Certificates".
2. Find the "Developer ID Application" entry. If two have the same name, compare the end dates and take the later one.
3. Select only that one row, not the key below it, and choose File > Export Items. Save it as a `.p12` outside the repository, with a new password. If `.p12` is greyed out, the private key is not included: check the tab and the row.
4. Add the secrets, then delete the file.

The run stops if the `.p12` holds two certificates or none, and lists them with their fingerprints and end dates. It also stops if the certificate has expired, and warns when it has less than 90 days left. Released apps keep working after that date, but a new version needs a new certificate.

To make the key, open Users and Access > Integrations > App Store Connect API > Team Keys and generate one with the role Developer. An individual key does not work here.

The app and its helper program, `deskpost-mcp`, are compiled on a machine without any secret. GitHub then asks for your approval, and a second machine packs both into the app, signs it, sends it to Apple and checks the finished files. Most answers take minutes, but the first can take hours. If the run stops because Apple took too long, choose "Re-run failed jobs" later. That signs again but does not compile again. It works for 7 days, as long as GitHub keeps the two compiled programs.

### The update key

A Mac installs an update only if it is signed with this key. It is not the Apple certificate. If you lose it, no installed copy can ever update itself again. The key in use was made while the app was called Sortwren, so your copies may be named `sortwren-update.key`. Renaming the app does not change the key. Make it once:

1. Turn off the network, then run this in the project folder. It asks twice for a new password:

   ```sh
   pnpm tauri signer generate -w ~/deskpost-update.key
   ```

2. Copy the file `deskpost-update.key` to two USB sticks that you keep apart. Store the password in two other places. Never keep the file and the password together. Then turn the network on again.
3. Test the second copy with a text file. `YOUR-STICK` is the name of that stick. Never use an app for this, because installed copies accept every app that was signed with the key.

   ```sh
   brew install minisign
   echo test > ~/key-test.txt
   pnpm tauri signer sign -f /Volumes/YOUR-STICK/deskpost-update.key ~/key-test.txt
   openssl base64 -d -A -in ~/key-test.txt.sig -out ~/key-test.txt.minisig
   openssl base64 -d -A -in ~/deskpost-update.key.pub -out ~/key-test.pub
   minisign -Vm ~/key-test.txt -p ~/key-test.pub
   ```

   The last line has to say "Signature and comment signature verified". A warning about a missing app version is right here.

4. Put the text of `deskpost-update.key.pub` into `plugins.updater.pubkey` in `src-tauri/tauri.conf.json`, with a pull request. This half is public.
5. Add two secrets to the environment `update-key`: `TAURI_SIGNING_PRIVATE_KEY` is the text of the key file, and `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` its password. The second command asks for it.

   ```sh
   gh secret set TAURI_SIGNING_PRIVATE_KEY --env update-key < ~/deskpost-update.key
   gh secret set TAURI_SIGNING_PRIVATE_KEY_PASSWORD --env update-key
   ```

6. Delete what is left on the Mac: `rm ~/deskpost-update.key* ~/key-test*`

If the key is lost or somebody else has it, see "Rollback".

### Variables

Add these under Settings > Secrets and variables > Actions > Variables, to the **repository** and not to an environment, because the jobs `check`, `windows` and `linux` have no access to one. None of them is secret.

| Variable                                                              | Value                                                                                                                                            |
| --------------------------------------------------------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------ |
| `APPLE_TEAM_ID`                                                       | Your Apple Team ID, ten capital letters and digits. A stable tag stops without it. Anyone can read it in a signed app                            |
| `SUPPORT_EMAIL`                                                       | Receives reports about AI answers, which Microsoft Store policy 11.16 requires. It ends up inside the app, so anyone who has the app can read it |
| `MSIX_IDENTITY_NAME`, `MSIX_PUBLISHER`, `MSIX_PUBLISHER_DISPLAY_NAME` | Copy them exactly from Partner Center > Product identity. `MSIX_PUBLISHER` starts with `CN=`. Without them there is no Windows package           |

### Merging

Under Settings > General > Pull Requests, allow only squash merging, with "Pull request title and description" as the default message. Each pull request then gives one line in the public notes of a release, which is its title. So write the title of a `feat`, `fix` or `perf` for users. The commit hook does not see it, so CI checks that it is a Conventional Commit. It does not see a change that you make while merging.

## Make a release

A tag such as `v1.2.0` is a stable release. A tag with a suffix, such as `v1.2.0-rc.1`, is a pre-release, to try everything except updates. The app never learns of a pre-release.

The first release is `v0.1.0`, without a pre-release before it. Do the rehearsal first, as a copy that cannot update itself cannot be repaired.

**The first release as Deskpost** counts as a first release too. The releases up to 0.1.1 are Sortwren, another app for the system: it does not update to Deskpost, and Deskpost does not open its mail. So leave out what needs a previous release: the installation over it in step 5, step 9 and point 10 of the smoke test. The rehearsal takes their place. Once it is published, mark 0.1.0 and 0.1.1 as pre-releases, so that no address for the latest release can lead to Sortwren.

1. On `main` with CI green, run one command. `gh` has to be signed in.

   ```sh
   pnpm release:prepare          # the next version, worked out from the commits
   pnpm release:prepare 1.2.0    # a version you choose
   ```

   It raises the version, writes the notes in `CHANGELOG.md` from the commits since the last release, records the database of that release if it is missing, and opens the pull request `chore(release): 1.2.0`. The notes have each `feat`, `fix` and `perf`, and each breaking change. The pull request lists the commits that are not in them.

2. Read the notes in the pull request. They become public as they are. To change a line, commit to the same branch. HTML, images and `@names` are refused, and CI checks the release before you merge. Merge nothing else before this pull request, or it ships without a note, now and later. If that happened, close it, delete its branch and start again with step 1.
3. Merge it. When CI has passed on `main`, its job `release` tags that commit and starts the release. What you merge later is not in it. If a job fails for a reason outside the code, choose "Re-run failed jobs", and it goes on from there. If GitHub refuses the tag, as it can when a workflow was changed on `main` meanwhile, the job prints the commands that tag the right commit by hand. If the code has to change, merge the fix and tag `main` by hand. This is one command, so a check that fails leaves no tag:

   ```sh
   git switch main && git pull --ff-only
   APPLE_TEAM_ID=$(gh variable get APPLE_TEAM_ID) node .github/scripts/check-release.mjs v1.2.0 &&
     git tag v1.2.0 &&
     git push origin v1.2.0
   ```

4. Approve twice when GitHub asks: first `release`, which signs the Mac app, then `update-key`, which signs the update when all files are there. A pre-release asks only for `release`. The run then makes a draft with your notes, which only you can see. If you run the job `draft` again, it replaces what you changed in the draft.
5. Download the files from the draft and check them: `shasum -a 256 -c SHA256SUMS`. Run the smoke test on every platform. From the second release on, also install the new version by hand over the previous one and open its mail, because the app cannot see a draft. Keep one Mac on the previous release for step 9. With only one Mac, test in a second user account, with the app in a folder `Applications` in its home folder.
6. Try the stores, but release nothing there yet. Both packages are in the workflow run and not in the draft:
   - `store-snap`: upload it to `edge` and test it, see "Snap Store". A snap from a file would get no updates.
   - `store-msix`, from 1.0.0 on: submit it in Partner Center with "Don't publish this submission until I select Publish now", and wait for certification. Windows installs it only after Microsoft has signed it. When there is no package, the run says why.
7. Open the draft on GitHub, tick "Set as the latest release" and click **Publish release**. Never publish a file named `-unsigned`. After this you can change only the title, the notes and the pre-release and latest marks. A wrong or missing file needs a new version.
8. Run `pnpm release:published v1.2.0`. It checks what a visitor gets. If it fails, stop and see "Rollback".
9. Right after that, open Settings > About on the Mac with the previous release and choose **Check for updates**, then **Restart to update**. The new version opens with its mail. With the previous `.deb`, the same check offers the download page. For the first release, both only say that Deskpost is up to date.
10. From 1.0.0 on, release the snap to `stable` and click **Publish now** in Partner Center.

GitHub goes first, because one click stops it. The stores install a new version without asking.

**A pre-release** is tagged by hand on its own branch, `release/v1.2.0-rc.1`, which need not be merged. `pnpm release:prepare --rc` changes the files and prints the steps. Without the Apple secrets its title ends in "(unsigned, do not publish)". After the test, delete the draft and leave the tag. If you publish a signed one, keep it marked as a pre-release, and run `pnpm release:published` for it too. The notes of `1.2.0` then start with those of its last pre-release.

On a Mac the app installs new versions itself. With the `.deb` it only says that there is one. The Microsoft Store updates the MSIX, and the Snap Store the snap.

### Build by hand

**macOS** (Xcode command line tools, both Rust targets). Compile first, without any Apple variable set. Delete `out` if it has files of an earlier version:

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
pnpm tauri build --target universal-apple-darwin --no-bundle
lipo -create target/aarch64-apple-darwin/release/deskpost-mcp target/x86_64-apple-darwin/release/deskpost-mcp \
  -output target/universal-apple-darwin/release/deskpost-mcp
```

Tauri joins only the app for both kinds of Mac, so the second command joins the helper.

Then sign with the scripts of the release. The first command lists each certificate with its 40-digit hash. `APPLE_SIGNING_IDENTITY` is that hash, not the name:

```sh
security find-identity -v -p codesigning
export APPLE_SIGNING_IDENTITY=...
export APPLE_API_ISSUER=... APPLE_API_KEY=... APPLE_API_KEY_PATH=/path/outside/the/repo.p8
node .github/scripts/macos-bundle.mjs
node .github/scripts/macos-archive.mjs
export APPLE_TEAM_ID=...
node .github/scripts/macos-check.mjs out/*
```

Leave `APPLE_CERTIFICATE` and `APPLE_CERTIFICATE_PASSWORD` unset, so that the certificate comes from your keychain. Use the hash because `codesign` stops when two certificates have the same name. Without any Apple variable, the same scripts make and check an `-unsigned` image.

The app has two programs in `Contents/MacOS`: `deskpost`, and the helper `deskpost-mcp` beside it. The two commands above make both, and `macos-bundle.mjs` stops before Tauri if one is missing. `macos-check.mjs` checks the helper like the program: that it is there and can start, that it is built for both kinds of Mac, and, in a signed app, that it has the same team, the hardened runtime, a secure timestamp and no entitlements. It stops at any other file in `Contents/MacOS`.

`macos-bundle.mjs` lets Tauri sign the app and the helper with the hardened runtime, notarise and staple it, and put it into a signed disk image. The script then notarises and staples that image too. When macOS is too busy to make the image, it runs Tauri again, twice at most, and the app is then signed and notarised again. `macos-check.mjs` opens the finished files again, and only its result counts: Tauri can report success although stapling failed. No entitlements are needed: the app is not sandboxed and is not built for the Mac App Store.

**Windows** (PowerShell, Visual Studio C++ build tools, and Strawberry Perl, which includes NASM, on the `PATH`):

```powershell
pnpm tauri build --no-bundle
./packaging/windows/pack-msix.ps1   # reads the MSIX_ variables
```

The build also makes `deskpost-mcp.exe`. The script copies only `deskpost.exe`, so the MSIX has no helper.

Without NASM the build stops, because OpenSSL would otherwise encrypt slowly. Git Bash has a Perl of its own that lacks modules, so set `OPENSSL_SRC_PERL` to the path of Strawberry Perl when you build there.

**Linux** (Ubuntu 22.04, the oldest supported base):

```sh
sudo apt-get install libwebkit2gtk-4.1-dev librsvg2-dev
pnpm tauri build --bundles deb
packaging/linux/clean-deb.sh target/release/bundle/deb/*.deb
```

The script takes out a media plugin that Tauri adds to every `.deb`. Deskpost plays no media, and Tauri uses the plugin only for apps that turn on its asset protocol. It expects two programs, `usr/bin/deskpost` and the helper `usr/bin/deskpost-mcp`, each one that everyone can start and only root can change, and it stops at any other file that nobody has reviewed. Tauri packs every program of the package, so a third one stops the release here and in `macos-check.mjs` until somebody has looked at it. The package is not signed. `SHA256SUMS` covers download errors, not a compromised release page.

The snap is made from the `.deb`, so both have the same program:

```sh
packaging/linux/pack-snap.sh target/release/bundle/deb/*.deb .
sudo snap install --dangerous ./deskpost_*.snap
```

It holds only Deskpost's own files, and of the two programs in the `.deb` only the app: `pack-snap.sh` copies `usr/bin/deskpost` and the list of licences, and `check-snap.sh` stops at a snap with any other file. GTK and WebKit come from Canonical's snap `gnome-46-2404`, a shared download of about 650 MB that many systems already have. `check-snap.sh` stops at any file or permission that nobody has reviewed. Do not add `password-manager-service`: it opens the passwords of every app. The release workflow also installs the snap on a virtual screen, opens the mailbox twice with an update in between, and looks into a snapshot (`try-snap.sh`).

## Rehearsal of an update

Do this before `v0.1.0`, and again when the updater, its plugin, its address, the name or identifier of the app, the update key or the signing changes. So do it before the first release as Deskpost too. You build two versions, 0.0.1 and 0.0.2, that know only a test key and a temporary repository. Never use the real update key here.

**Never open one of them in your own account on the Mac.** They use the same folder and the same keychain entries as the real app.

### 1. Prepare

1. Install the Rust of the releases beside the one from Homebrew, which cannot build for Intel. The version is `rust` in `scripts/licences/choices.json`:

   ```sh
   brew install rustup
   export PATH="$(brew --prefix rustup)/bin:$PATH"
   rustup toolchain install 1.100.1 --target aarch64-apple-darwin,x86_64-apple-darwin
   ```

2. Under System Settings > Users & Groups, add a second user to the Mac, as an administrator.
3. Make the test key, a configuration for each version, and the temporary repository:

   ```sh
   mkdir ~/deskpost-rehearsal
   pnpm tauri signer generate -w ~/deskpost-rehearsal/test.key -p ''
   for version in 0.0.1 0.0.2; do
     printf '{ "version": "%s", "plugins": { "updater": { "endpoints": ["%s"], "pubkey": "%s" } } }\n' \
       $version https://github.com/mrgodhani/deskpost-rehearsal/releases/latest/download/latest.json \
       "$(cat ~/deskpost-rehearsal/test.key.pub)" > ~/deskpost-rehearsal/$version.json
   done
   gh repo create deskpost-rehearsal --public --add-readme
   ```

### 2. Build both versions

Open two terminal windows in the project folder, on `main`. The **first** only compiles. It never gets an Apple variable, because other people's build scripts run there. The second line has to print nothing:

```sh
export PATH="$(brew --prefix rustup)/bin:$PATH" RUSTUP_TOOLCHAIN=1.100.1
env | grep APPLE_
```

The **second** signs. Set the variables there as in "Build by hand":

```sh
export APPLE_SIGNING_IDENTITY=... APPLE_API_ISSUER=... APPLE_API_KEY=... APPLE_API_KEY_PATH=...
```

1. First window: compile 0.0.1, and join the helper as in "Build by hand".

   ```sh
   pnpm tauri build --target universal-apple-darwin --no-bundle --config ~/deskpost-rehearsal/0.0.1.json
   lipo -create target/aarch64-apple-darwin/release/deskpost-mcp target/x86_64-apple-darwin/release/deskpost-mcp \
     -output target/universal-apple-darwin/release/deskpost-mcp
   ```

2. Second window: pack, sign and check it. The first line tells the scripts the version.

   ```sh
   export GITHUB_REF_TYPE=tag GITHUB_REF_NAME=v0.0.1
   node .github/scripts/macos-bundle.mjs --config ~/deskpost-rehearsal/0.0.1.json
   node .github/scripts/macos-archive.mjs
   APPLE_TEAM_ID=... node .github/scripts/macos-check.mjs out/Deskpost_0.0.1_*
   ```

3. Give 0.0.2 a change to the mail database, so that you also see what an older version does with newer mail. Never commit it.

   ```sh
   echo 'CREATE TABLE rehearsal (id INTEGER);' > crates/core/src/store/rehearsal.sql
   sed -i '' '/^const MIGRATIONS/,/^];/ s/^];/include_str!("rehearsal.sql"),\n];/' crates/core/src/store/mod.rs
   ```

4. Repeat steps 1 and 2 with 0.0.2 in every place. Then take the change out again:

   ```sh
   git restore crates/core/src/store/mod.rs
   rm crates/core/src/store/rehearsal.sql
   ```

5. Sign the update with the test key and write its feed:

   ```sh
   pnpm tauri signer sign -f ~/deskpost-rehearsal/test.key -p '' --app-version 0.0.2 out/Deskpost_0.0.2_universal.app.tar.gz
   node .github/scripts/feed.mjs v0.0.2 out --config ~/deskpost-rehearsal/0.0.2.json
   ```

6. Make two false updates, which the app has to refuse. `changed` has an altered archive, `other` a signature from another key:

   ```sh
   mkdir ~/deskpost-rehearsal/changed ~/deskpost-rehearsal/other
   cp out/Deskpost_0.0.2_universal.app.tar.gz ~/deskpost-rehearsal/changed
   cp out/Deskpost_0.0.2_universal.app.tar.gz ~/deskpost-rehearsal/other
   echo x >> ~/deskpost-rehearsal/changed/Deskpost_0.0.2_universal.app.tar.gz
   pnpm tauri signer generate -w ~/deskpost-rehearsal/other.key -p ''
   pnpm tauri signer sign -f ~/deskpost-rehearsal/other.key -p '' --app-version 0.0.2 ~/deskpost-rehearsal/other/Deskpost_0.0.2_universal.app.tar.gz
   jq --rawfile other ~/deskpost-rehearsal/other/Deskpost_0.0.2_universal.app.tar.gz.sig \
     '.platforms[].signature |= if . == "" then . else $other end' \
     out/latest.json > ~/deskpost-rehearsal/other/latest.json
   ```

7. Publish 0.0.1, and 0.0.2 with the altered archive. The first line is for every `gh` command in this window:

   ```sh
   export GH_REPO=mrgodhani/deskpost-rehearsal
   gh release create v0.0.1 --title 0.0.1 --notes Rehearsal out/Deskpost_0.0.1_*
   gh release create v0.0.2 --title 0.0.2 --notes Rehearsal \
     out/Deskpost_0.0.2_universal.dmg out/latest.json ~/deskpost-rehearsal/changed/*
   ```

### 3. Try it on the Mac

Switch to the second user.

1. Download the disk image of 0.0.1 with Safari from <https://github.com/mrgodhani/deskpost-rehearsal/releases/tag/v0.0.1>. Drag Deskpost to Applications.
2. Add an account with synthetic mail. Answer the question about updates with "Only when I ask".
3. Quit, then keep a copy of the mail:

   ```sh
   cp -R ~/"Library/Application Support/app.deskpost.desktop" ~/before
   ```

**"Go back"** below means: quit, drag 0.0.1 from the disk image to Applications again, and put the copy back:

```sh
rm -r ~/"Library/Application Support/app.deskpost.desktop"
cp -R ~/before ~/"Library/Application Support/app.deskpost.desktop"
```

**"Check"** means Settings > About > **Check for updates**. No try may ask for the password of the Mac.

- [ ] **Altered archive.** Check. The app says that the download could not be confirmed as a genuine update, and stays 0.0.1.
- [ ] **Another key.** Run this in the second window, then check. The answer is the same.

  ```sh
  gh release upload v0.0.2 --clobber out/Deskpost_0.0.2_universal.app.tar.gz ~/deskpost-rehearsal/other/latest.json
  ```

- [ ] **Proxy.** Publish the right feed, start a small proxy, and set it for the whole Mac. In your own account:

  ```sh
  gh release upload v0.0.2 --clobber out/latest.json
  networksetup -setsecurewebproxy Wi-Fi 127.0.0.1 8899
  node -e '
  const net = require("node:net")
  require("node:http").createServer().on("connect", ({ url }, client) => {
    console.log(url)
    const [host, port] = url.split(":")
    const server = net.connect(port, host, () => client.write("HTTP/1.1 200 OK\r\n\r\n"))
    server.on("error", () => client.destroy()).pipe(client)
    client.on("error", () => server.destroy()).pipe(server)
  }).listen(8899, "127.0.0.1")'
  ```

  Check. Version 0.0.2 is ready, and the window with the proxy names `github.com:443` and `release-assets.githubusercontent.com:443`. Stop it with Ctrl-C, then run `networksetup -setsecurewebproxystate Wi-Fi off`.

- [ ] **Restart.** Send a message, open a new draft and write a line, and choose **Restart to update** while "Undo" is still there. The undo time is not shorter, and the message arrives once. Then 0.0.2 opens by itself, in front of other windows, and says that it was updated. The draft, the account, the mail, the password and the settings are there.
- [ ] **Newer mail.** Quit, and drag only 0.0.1 back, without the copy of the mail. The app says that a newer version made the mail. Its button **Check for updates** leads to 0.0.2, and the mail opens.
- [ ] **Quit.** Go back and check. When 0.0.2 is ready, quit. Deskpost stays closed. Open it: it is 0.0.2.
- [ ] **Shut down.** Go back and check. When 0.0.2 is ready, shut down the Mac. Afterwards 0.0.1 or 0.0.2 opens with its mail.
- [ ] **From the disk image.** Go back, but open Deskpost inside the disk image. Check. It offers only **Download**.
- [ ] **From Downloads.** Quit. Download `Deskpost_0.0.1_universal.app.tar.gz` with Safari, unpack it with a double-click, and open Deskpost in Downloads. Check. It offers only **Download**.
- [ ] **Without administrator rights.** Quit. In your own account, turn off "Allow this user to administer this computer" for the second user, and restart the Mac. Open 0.0.1 in Applications as that user and check. It offers only **Download**.
- [ ] **Other Macs.** Repeat "Restart" and "Quit" on Intel and on another macOS, as far as you have them. Write down in the pull request what you could not try.

### 4. Try it on Ubuntu

Copy `0.0.1.json` to an Ubuntu 22.04 with the same Rust and Node. On a clean `main`:

```sh
pnpm tauri build --bundles deb --config 0.0.1.json
packaging/linux/clean-deb.sh target/release/bundle/deb/*_0.0.1_*.deb
packaging/linux/pack-snap.sh target/release/bundle/deb/*_0.0.1_*.deb .
```

- [ ] Install the `.deb` and check. Version 0.0.2 is available, and **Download** opens its page in the browser.
- [ ] Remove it, then run `sudo snap install --dangerous ./deskpost_0.0.1_*.snap`. Settings > About says that the Snap Store keeps Deskpost up to date, and has no button to check.

### 5. Clean up

1. On GitHub, delete the repository `deskpost-rehearsal` in its settings.
2. Delete the second user with its home folder, and Deskpost in Applications. A test build must not stay anywhere, as it trusts the test key.
3. Delete the test keys and the files, and close both terminal windows: `rm -r ~/deskpost-rehearsal out`
4. If you use Deskpost yourself, install the published version again.

## Licences of other software

Every build carries the licence notices of the software in it. `pnpm notices` makes the list in `licences/`, and each release build runs it first. It reads what Cargo and pnpm put into the app, copies the authors' own texts, and adds what `scripts/licences/choices.json` says by hand. The app shows the list under About, the `.deb` has it as `/usr/share/doc/deskpost/copyright`, and each release has it as a text file.

CI runs it on every pull request. It stops and names the package when somebody has to look:

| It says                                         | What to do                                                                                                                                                                                                                         |
| ----------------------------------------------- | ---------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| the licence is not on the list of accepted ones | Use another library if the licence is copyleft or limits use. Otherwise ask the owner. Then add it to `ACCEPTED` in `scripts/licences/expression.mjs`, or as `also` for one package in `choices.json`                                                                                                      |
| has no licence text, or has a text with a blank | Copy the text from the package's public source at this version into `scripts/licences/texts/`, unchanged. Name it in `add`, and its address under `texts`. If there is none, use `MIT.txt`. Never make up a name or a year        |
| is only used for building                       | Find out whether its own code ends up in the app. If not, add it to `buildOnly`. If so, add it to `packages` with its `systems`                                                                                                    |
| another version was reviewed                    | Compare the old and the new source for what the entry describes, then change the version                                                                                                                                         |
| Rust is in use, but the notices of another      | Compare `library/` of both versions in the `rust-src` component: its licence files, and the packages in `library/vendor` that the standard library uses. Change `RUST_VERSION` in both workflows and `rust` in `choices.json` together |
| the interface now contains                      | Read the licence of the package, and add it to `interface`. This one stops `pnpm build`                                                                                                                                           |

Two things are not checked by a program. A licence text in a comment of a new package is not found, only its copyright line. And after an update of Tauri, look at what its packages contain, as it once added a media plugin to the `.deb`.

## Microsoft Store

The Store takes the MSIX, signs and hosts it, and installs updates. It accepts no version below 1.0.0, and the package needs Windows 11, because an MSIX from the Store cannot install the WebView2 runtime. `packaging/windows/pack-msix.ps1` makes it, as Tauri does not make MSIX packages.

**Do not submit it before the packaged app has passed the checks below on a real Windows 11 machine.** That has not been done yet. The script uses MakeAppx, which is part of the Windows SDK. Microsoft's newer `winapp` tool can also package Tauri apps, but it is in public preview and sends usage data unless `WINAPP_CLI_TELEMETRY_OPTOUT=1` is set.

What packaging changes:

- **Credentials.** The app runs with full trust, outside an app container, so it uses the ordinary Windows Credential Manager. Microsoft documents that uninstalling removes redirected files and registry entries. It does not say that credentials are removed, so assume they stay. Users should choose "Erase everything on this computer" in Deskpost before uninstalling. Removing accounts is not enough: it deletes their passwords, not AI keys or the key to the database.
- **Mail database.** Windows redirects new files under `AppData` to a private folder for the package and **deletes it on uninstall**. That includes drafts and mail that has not been sent. The key to the database may stay in Credential Manager, where it still opens a backup copy of the file. After "Erase everything" the key that stays belongs to an empty file.
- **Notifications.** The notification plugin identifies the app by `app.deskpost.desktop`, while a packaged app has its own identity. Notifications may not appear.
- **`runFullTrust`** is a restricted capability. Partner Center asks why it is needed: Deskpost is a Win32 desktop app that opens mail server connections and uses Credential Manager.

To test without a certificate, turn on Developer Mode, run the script, then:

```powershell
Add-AppxPackage -Register target/release/bundle/msix/layout/AppxManifest.xml
```

Check that a password and the key to the mail survive a restart, notifications appear, attachments open and save, a second launch focuses the first window, and upgrading keeps the database. Then run the Windows App Certification Kit.

### The privacy form and agent access

The Store package has no agent access: it has no helper, and the app in it does not listen. So nothing that an agent does applies to the answers in Partner Center, and they stay as the checklist below has them. Read them again before each submission all the same, for these reasons:

- The privacy policy is one page for every version, and since agent access it has the part "AI agents on your computer". It says that Deskpost for Windows does not have agent access yet. Check that the page at the address in the form still says so.
- Do not name agent access in the listing, the screenshots or the certification notes of the Store. Policy 10.1 asks that they are accurate for this package.
- The answers on personal information and on generative AI are about Deskpost's own AI, with its preview and its consent. An agent reads mail without a preview and passes it to a company that Deskpost does not know. On the day the MSIX gets the helper, the answers for 10.5.1, 10.5.2, 10.5.3 and 11.16 are no longer complete. Write them again, and ask the lawyer, before that package is submitted.

### Submission checklist

Policy numbers refer to [Microsoft Store Policies](https://learn.microsoft.com/en-us/windows/apps/publish/store-policies) 7.20, effective 22 October 2026.

- [ ] **10.5.1** Privacy policy address entered. Win32 products "must always have privacy policies". Answer Yes to accessing personal information.
- [ ] The answers of the privacy form are read again against the package: it has no agent access, and neither the listing nor the notes name it. See "The privacy form and agent access".
- [ ] **10.5.2** Consent is opt-in before personal information goes to a third party, and can be withdrawn. Check the AI preview, that no provider gets mail before its conditions are confirmed, and that automatic sorting is off by default and can be turned off.
- [ ] **10.5.3** Mail contains other people's personal information. The app reminds the user of it above every Send button for AI and in the dialog for automatic sorting. Ask the lawyer how the consent rule applies when a user sends a message to an AI provider.
- [ ] **10.5.4** Personal information is sent using modern cryptography. TLS is always verified. The database on the computer is encrypted with SQLCipher (AES-256).
- [ ] **11.16** Live generative AI is disclosed in the listing, and "This product incorporates generative AI features" is ticked.
- [ ] **11.16** The app gives users "a means ... to report inappropriate content to the developer". **Do not submit until the app has this.**
- [ ] **10.2.4** The description begins by saying that an email account is required and that AI features need a key from a third-party provider.
- [ ] **10.2.7** The user can uninstall cleanly. The listing says to choose "Erase everything on this computer" first.
- [ ] **10.3.1** Certification notes include a working test mail account with synthetic mail, and a limited AI key. Revoke both afterwards.
- [ ] **10.1** Name, description and screenshots are accurate. Screenshots use sample data and say so.
- [ ] Age rating questionnaire, category, at least one screenshot and a 1:1 logo.
- [ ] MSIX: `.msix` uploaded, `runFullTrust` explained, certification kit passed.

## Snap Store

Once:

1. Read the Store's terms, also for rules about apps written with AI.
2. Register the name `deskpost` at <https://snapcraft.io/register-snap>. A person at Canonical may check it. The name cannot be changed later.
3. Enter the description, the screenshots with sample data, the licence MIT, the contact and the privacy policy address. Say first that an email account is needed, and that AI features need a key from another provider. Do not name agent access: the snap does not have it.

For each release:

1. Upload to the test channel. `snapcraft login` asks for your Ubuntu account. On a Mac, `brew install snapcraft` gives you the command.

   ```sh
   snapcraft upload --release=edge deskpost_<version>_amd64.snap
   ```

   The first upload may wait for a reviewer because of the name on the session bus. The answer: it is `app.deskpost.desktop.SingleInstance`, and a second start uses it to bring the first window forward.

2. Install it from there with `sudo snap install --edge deskpost`, and run the smoke test on Ubuntu with GNOME and on a system with KDE.
3. Release the same revision to `stable`, from 1.0.0 on: `snapcraft release deskpost <revision> stable`.

**Never tell people to run `snap revert`, and do not release an older revision again, if the database changed in between.** The mail is in `~/snap/deskpost/common`, which does not go back with the program, and an older program may not open it. Release a newer version instead.

## Smoke test

Use the downloaded release file on a clean machine, with a test account that holds only synthetic mail.

1. Install. No security warning appears on macOS. On Windows, install from the Store, or register the package as shown above. The publisher name is correct.
2. Open the app. The window appears, resizes down to 1320 by 768 but no further, and follows light and dark mode.
3. Add an account with an app password. Quit and reopen. The account still connects.
4. Read an HTML message. Remote images are blocked, and "load images" shows them. A link opens in the browser, not in the app.
5. Send a message with an attachment to yourself. It arrives once and opens correctly. Undo send works.
6. Archive, undo, then delete. The server shows the same state.
7. Go offline. Synced mail still opens and search still works. Reconnect. Queued changes reach the server.
8. Add an AI key. Nothing can be sent until its conditions are confirmed. Ask for a summary. The preview names the provider and shows the text, and nothing is sent before you confirm. The AI log lists the request.
9. Receive mail in the background. A notification appears.
10. Install over the previous version, if there is one as Deskpost. Accounts, mail and settings are kept.
11. Remove the account. Its password is gone from the system's credential store.
12. Quit, and open `mail.db` in a text editor or an SQLite viewer. No word of the test mail is in it, and the viewer cannot open it.
13. Copy `mail.db` into the data folder of another computer and open the app there. It says that the key is missing. Start over. The mailbox is empty, and the copy is still in the folder with the date in its name.
14. Erase everything. The credential store has one entry left for Deskpost. It begins with `database:`, and it is not the one from before.

Also, for the snap:

1. `snap connections deskpost` shows no `password-manager-service`, `home` or `removable-media`.
2. Lock the keyring and open the app. It asks for the keyring's password, or says what to do. After unlocking, the mail is there.
3. Restart the computer. The mail opens and the account connects.
4. Save an attachment to a USB stick, and attach a file from it. The message names the file.
5. `sudo snap refresh` to a newer revision keeps accounts, mail and settings.
6. Try Wayland and X11.
7. Erase everything, then remove the snap. `snap saved` may list a snapshot. After `sudo snap restore <number>`, the old mail cannot be opened.

In steps 11 and 14 above, the snap has no entries in the credential store. They are in `passwords.keyring`, which cannot be read.

### Agent access

For the Mac app and the `.deb`, by hand before each release. No program does these: they need a notarised app and real agents, which send what they read to their companies. Use the test account with synthetic mail only.

The helper from a notarised app. Use a Mac that never ran a development build of Deskpost and has no Rust and no Xcode, so that nothing has told macOS to trust code of yours. Install from the downloaded disk image into Applications, then:

```sh
/Applications/Deskpost.app/Contents/MacOS/deskpost-mcp --version
codesign --verify --strict -vv /Applications/Deskpost.app/Contents/MacOS/deskpost-mcp
codesign -dvv /Applications/Deskpost.app/Contents/MacOS/deskpost-mcp
```

1. The first command prints the version of the release, and macOS shows no warning and no dialog. Run it once from Terminal and once as an agent starts it, in step 4.
2. The second says "valid on disk" and "satisfies its Designated Requirement". The third names your team, the same as for `Contents/MacOS/deskpost`, with `flags=0x10000(runtime)` and a `Timestamp`.
3. On Linux, after installing the `.deb`: `deskpost-mcp --version` prints the same version, and `dpkg -L deskpost` lists `/usr/bin/deskpost-mcp`.

The three agents, on the Mac and on Linux, each in its current version: Claude Code, Codex and Cursor. Before you start, check that each still has the name that Settings › Agents shows for it, and that its way to add an MCP server is still the one the command or the settings block uses.

4. Turn on "Allow agents to connect". Add the agent, copy the command or the block, and run it. The page says "The agent reached Deskpost". The command names the helper inside the installed app, `/Applications/Deskpost.app/Contents/MacOS/deskpost-mcp` or `/usr/bin/deskpost-mcp`.
5. Before it has an account, ask the agent to search the mail. It gets no mail. Give it "Read, organise and draft" in the test account. The consent dialog appears once.
6. Ask for one search and one read. The answer has the synthetic mail, and the list "What agents did" has both entries.
7. Ask for one change, such as archiving a conversation. The line at the foot of the sidebar reports it. Open the list with "Review" and choose Undo. The conversation is back, and the server shows the same state.
8. Ask for one draft. It is in Drafts with "By" and the agent's name, the composer shows "Written by" with the name, and nothing was sent. Ask the agent to send it. It cannot.
9. Quit Deskpost and ask the agent again. It says that Deskpost is not open, and Deskpost does not start. Open Deskpost. The next call works without restarting the agent.
10. Pause the agent, then remove it. Each stops its next call at once.

Also, for the two store packages, once per release: Settings › Agents shows the one line that agent access is not available in this version, `unsquashfs -l deskpost_*.snap` lists no `deskpost-mcp`, and the folder `layout` of the MSIX has no `deskpost-mcp.exe`.

## Rollback

Installed copies cannot be recalled, so the fix is always a newer version.

1. **Stop new installs.** On GitHub, edit the release and mark it as a pre-release. <https://github.com/mrgodhani/deskpost/releases/latest> then leads to the release before it. Check that. Installed copies are then no longer offered the bad version either. The first release, and the first as Deskpost once those of Sortwren are marked as pre-releases, has none before it: the address then leads to the list of releases, where people can still download the bad one. In that case delete the release, or put a warning at the top of its notes until the fix is out. Its version number stays used either way. Do not go on in the stores. If they have the version already, submit the previous package again in Partner Center, or make the product unavailable. For the snap, see "Snap Store". None of this changes what people already have.
2. **Do not tell people to reinstall an older version** if the bad release changed the database. An older app may not open a newer one. Check the number of `MIGRATIONS` in both versions first. A build from before the database was encrypted cannot open it at all.
3. **Release a fix.** Revert the change on `main` and make a release with a higher version. The Store only updates to a higher version. Never move a tag or use its number again.
4. **Do not tell people to delete Deskpost's entries** from their credential store. One of them is the key to their mail, and nobody can restore it.
5. **If a credential leaked**, it matters which one:
   - **The API key:** revoke it at once in App Store Connect, only that one, and set a new one. Released apps are not affected.
   - **The update key:** whoever has it and can also publish on GitHub can put any program on every Mac with Deskpost. Secure the GitHub account first: a new password, and no unknown sessions, tokens or keys. Then the key has to change. Do not just put a new one into the app, because installed copies accept only the old one. It takes one more release that is signed with the old key and contains the new one, and changes to the release scripts first.
   - **The certificate:** do not revoke it yourself. Ask Apple first, at <product-security@apple.com>. Apps signed with a revoked certificate can no longer be installed, and may no longer open where they are installed.
6. **If the update key is lost** with all its copies, the job `feed` stops, and no installed copy can update itself any more. Before the next release, change `feed.mjs` and the job in a pull request, so that `latest.json` has an empty signature for the Mac. Installed copies then offer the download page.
7. Say what failed, what is safe and what to do next in the release notes.

### A tag that failed or was not published

If the code was not the cause, run the failed jobs again. Otherwise delete the draft, leave the tag, and prepare the next number. Count from the last release that people got. The notes then have everything since that one, so delete the section of the version that failed in the pull request:

```sh
pnpm release:prepare 1.2.1 --since v1.1.0     # v1.2.0 was tagged but never published
```

If that was the first release, there is no earlier stable tag: leave out `--since`, name the version, and move the notes by hand from the old section to the new one.
