# Releasing Sortwren

A version tag builds a draft release in GitHub Actions. Nothing is public until you publish the draft. External facts below were checked on 26 December 2026.

| Platform                             | File                                     | Needs                                                  |
| ------------------------------------ | ---------------------------------------- | ------------------------------------------------------ |
| macOS 13.3 or later                  | `Sortwren_<version>_universal.dmg`       | Developer ID certificate and notarisation              |
| Windows, website                     | `Sortwren_<version>_x64-setup.exe`       | Code signing                                           |
| Windows, Store as MSIX (recommended) | `Sortwren_<version>.0_x64.msix`          | Partner Center identity. No certificate and no hosting |
| Windows, Store as EXE (fallback)     | `Sortwren_<version>_x64-store-setup.exe` | Code signing and a permanent download address          |
| Linux                                | `.AppImage`, `.deb`                      | Nothing                                                |

macOS 13.3 is the minimum because it is the first version whose built-in WebKit matches Safari 16.4, which the styles need. Updating Safari on an older macOS does not guarantee that other apps get the newer WebKit.

## What only the owner can do

- [ ] **Publisher name.** Replace `REPLACE ME: legal publisher name` in `src-tauri/tauri.conf.json`. It must differ from "Sortwren", or the Store rejects it. The release workflow stops until this is done.
- [ ] **Privacy policy.** Have `docs/privacy.md` reviewed by a lawyer, fill in its placeholders and host it at a public HTTPS address. Google and the Microsoft Store both need the link.
- [ ] **Apple.** Join the Apple Developer Program (US$99 a year). The Account Holder must create the Developer ID Application certificate.
- [ ] **Partner Center.** Open an account at <https://storedeveloper.microsoft.com>. There is no registration fee. An individual account cannot be changed to a company account later. Microsoft directs freelancers and developers distributing in the course of a trade to a company account. Reserve the name "Sortwren".
- [ ] **Windows signing.** Needed for the website installer and the Store EXE, not for the Store MSIX. The workflow supports Azure Artifact Signing. Public certificates are limited to organisations in listed countries and to individuals in the United States or Canada. Identity checks take 1 to 30 business days or longer. Certificates issued by other authorities since June 2023 keep the key on hardware, so they need a different `signCommand`.
- [ ] **Google sign-in.** See below.
- [ ] **Microsoft sign-in.** See below.
- [ ] **Legal reading of the Gemini terms.** They allow only paid services for users in the EEA, Switzerland and the UK, describe the API as "not for consumer use", and bar apps likely to be used by under-18s. Whether that covers an app where each user brings a key is not stated.
- [ ] **Download site.** Still undecided in `PRODUCT.md`. The app is free and under the MIT licence (`LICENSE`).

### Google OAuth

1. Create a Google Cloud project and an OAuth client of type **Desktop app**.
2. Set up the consent screen with the scope `https://mail.google.com/`, the app home page and the privacy policy.
3. Submit for restricted-scope verification.

What to expect:

- The scope is **restricted**, so verification is required. Google estimates six weeks and does not guarantee it.
- **Google may refuse it.** Its FAQ says an IMAP app should request this scope only if it needs to delete mail permanently, bypassing Trash. Otherwise it must use the Gmail API with narrower scopes. Sortwren has "delete forever", so explain and demonstrate it in the submission. A refusal would mean building a Gmail API transport.
- A yearly security assessment (CASA) applies to apps that reach restricted data "from or through a third-party server". Sortwren has no server, but Google publishes no clear exemption for local apps. Ask Google in writing. Google charges nothing. Independent assessors set their own prices.
- Until it is verified, the app shows a warning screen and is capped at 100 new users in total. In "Testing" status, refresh tokens expire after 7 days.
- Gmail data must never train or improve general AI models. Transfers to an AI provider need user consent for a visible feature, and the policy asks for protection against prompt injection.
- App passwords work without any of this for accounts that allow them.

### Microsoft OAuth

1. Register an app in Microsoft Entra that accepts work, school and personal accounts.
2. Under **Mobile and desktop applications**, add the redirect `http://localhost`. To use `http://127.0.0.1`, edit the app manifest, because the portal does not accept it. Do not create a client secret.
3. Add the delegated permissions `IMAP.AccessAsUser.All`, `SMTP.Send` and `offline_access`.
4. Complete publisher verification. It is free, but needs a verified Partner Program account and a domain that is not `onmicrosoft.com`.

What to expect:

- Many work and school tenants, including new ones by default, require **an administrator to approve** mail access for apps Microsoft has not listed. Publisher verification does not remove this.
- Personal Outlook.com accounts are not affected by that rule. Their owners must first turn on IMAP in Outlook.com settings.

In the Google Cloud project, also enable the Gmail API: Sortwren asks it for the address that signed in.

Client IDs are not secrets, and are built into a release (see "Set up GitHub"). Without them, Sortwren asks each user to enter their own.

## Set up GitHub

Create an environment named `release`. Require your approval and limit it to `v*` tags, so that only an approved release can read the signing secrets.

Add these **secrets**. Set all of a group or none. With none, signing is skipped with a warning and the files are named `-unsigned`. With some, the build fails.

| Group   | Secret                                                      | Value                                                                                  |
| ------- | ----------------------------------------------------------- | -------------------------------------------------------------------------------------- |
| macOS   | `APPLE_CERTIFICATE`                                         | Developer ID certificate and key as a `.p12`, base64: `openssl base64 -A -in cert.p12` |
|         | `APPLE_CERTIFICATE_PASSWORD`                                | Password of the `.p12`                                                                 |
|         | `APPLE_SIGNING_IDENTITY`                                    | `Developer ID Application: Name (TEAMID)`                                              |
|         | `APPLE_API_ISSUER`, `APPLE_API_KEY`                         | Issuer ID and key ID of an App Store Connect API key with Developer access             |
|         | `APPLE_API_KEY_BASE64`                                      | The key's `.p8` file, base64. Apple lets you download it once                          |
| Windows | `AZURE_TENANT_ID`, `AZURE_CLIENT_ID`, `AZURE_CLIENT_SECRET` | An app registration allowed to sign with the certificate profile                       |
|         | `SIGNING_ENDPOINT`, `SIGNING_ACCOUNT`, `SIGNING_PROFILE`    | Artifact Signing endpoint, account and certificate profile                             |

Add these **variables** for the MSIX, copied exactly from Partner Center > Product identity: `MSIX_IDENTITY_NAME`, `MSIX_PUBLISHER` (starts with `CN=`) and `MSIX_PUBLISHER_DISPLAY_NAME`.

Add these to the **repository**, not to the environment, because every build reads them. They end up inside the app, so anyone who has the app can read them.

| Kind     | Name                                      | Value                                                                      |
| -------- | ----------------------------------------- | -------------------------------------------------------------------------- |
| Variable | `GOOGLE_CLIENT_ID`, `MICROSOFT_CLIENT_ID` | The registrations for browser sign-in                                      |
| Secret   | `GOOGLE_CLIENT_SECRET`                    | Issued by Google with the client ID                                        |
| Variable | `SUPPORT_EMAIL`                           | Receives reports about AI answers. Microsoft Store policy 11.16 requires it |

## Make a release

1. On `main` with CI green, set the same version in `package.json` and under `[workspace.package]` in `Cargo.toml`. Run `cargo check` to update `Cargo.lock`, then merge.
2. Check, then tag:

   ```sh
   node .github/scripts/check-release.mjs v1.2.0
   git tag v1.2.0
   git push origin v1.2.0
   ```

3. Approve the `release` environment when GitHub asks.
4. Download the files from the draft and check them: `shasum -a 256 -c SHA256SUMS`.
5. Run the smoke test on every platform.
6. Publish the draft. Never publish a file named `-unsigned`.

The app has no updater. People who install from the website must download new versions themselves. The Store updates the MSIX.

### Build by hand

**macOS** (Xcode command line tools, both Rust targets):

```sh
rustup target add aarch64-apple-darwin x86_64-apple-darwin
export APPLE_SIGNING_IDENTITY='Developer ID Application: Example Ltd (TEAMID)'
export APPLE_API_ISSUER=... APPLE_API_KEY=... APPLE_API_KEY_PATH=/path/outside/the/repo.p8
pnpm tauri build --target universal-apple-darwin --bundles app,dmg
app=target/universal-apple-darwin/release/bundle/macos/Sortwren.app
codesign --verify --deep --strict "$app" && xcrun stapler validate "$app" && spctl -a -t exec -vv "$app"
```

Tauri signs with the hardened runtime, sends the app to Apple and staples the result. The first notarisation can take hours. No entitlements are needed: the app is not sandboxed and is not built for the Mac App Store.

**Windows** (PowerShell, Visual Studio C++ build tools):

```powershell
$env:AWS_LC_SYS_PREBUILT_NASM = 1   # unless NASM is installed
pnpm tauri build --no-bundle
pnpm tauri bundle --bundles nsis
pnpm tauri bundle --bundles nsis --config src-tauri/tauri.microsoftstore.conf.json
./packaging/windows/pack-msix.ps1   # reads the MSIX_ variables
```

The two installers have the same file name, so move the first before building the second. To sign, add `--config` with a file that sets `bundle.windows.signCommand`, as `release.yml` does.

**Linux** (Ubuntu 22.04, the oldest supported base):

```sh
sudo apt-get install libwebkit2gtk-4.1-dev librsvg2-dev patchelf xdg-utils
pnpm tauri build --bundles appimage,deb
```

The AppImage and deb are not signed. `SHA256SUMS` covers download errors, not a compromised release page.

## Microsoft Store: MSIX or EXE

|          | MSIX                                                                        | EXE                                                                   |
| -------- | --------------------------------------------------------------------------- | --------------------------------------------------------------------- |
| Signing  | The Store signs it                                                          | You sign the installer and every executable inside it (policy 10.2.9) |
| Hosting  | The Store hosts it                                                          | You host it at a versioned HTTPS address whose file never changes     |
| Updates  | The Store installs them                                                     | You submit a new address for each version                             |
| Built by | `packaging/windows/pack-msix.ps1`. Tauri does not make MSIX packages        | Tauri                                                                 |
| Windows  | 11 only, because an MSIX from the Store cannot install the WebView2 runtime | 10 and 11. The WebView2 installer is included, about 127 MB           |
| Version  | 1.0.0 or later. The Store does not accept 0 as the first number             | Any                                                                   |

**Recommendation: submit the MSIX**, once the packaged app has passed the checks below on a real Windows 11 machine. That has not been done yet. The script uses MakeAppx, which is part of the Windows SDK. Microsoft's newer `winapp` tool can also package Tauri apps, but it is in public preview and sends usage data unless `WINAPP_CLI_TELEMETRY_OPTOUT=1` is set.

What packaging changes:

- **Credentials.** The app runs with full trust, outside an app container, so it uses the ordinary Windows Credential Manager. Microsoft documents that uninstalling removes redirected files and registry entries. It does not say that credentials are removed, so assume they stay. Users should remove their accounts in Sortwren before uninstalling.
- **Mail database.** Windows redirects new files under `AppData` to a private folder for the package and **deletes it on uninstall**. That includes drafts and mail that has not been sent.
- **Notifications.** The notification plugin identifies the app by `app.sortwren.desktop`, while a packaged app has its own identity. Notifications may not appear.
- **`runFullTrust`** is a restricted capability. Partner Center asks why it is needed: Sortwren is a Win32 desktop app that opens mail server connections and uses Credential Manager.

To test without a certificate, turn on Developer Mode, run the script, then:

```powershell
Add-AppxPackage -Register target/release/bundle/msix/layout/AppxManifest.xml
```

Check that a password survives a restart, sign-in through the browser returns to the app, notifications appear, attachments open and save, a second launch focuses the first window, and upgrading keeps the database. Then run the Windows App Certification Kit.

### Submission checklist

Policy numbers refer to [Microsoft Store Policies](https://learn.microsoft.com/en-us/windows/apps/publish/store-policies) 7.20, effective 22 October 2026.

- [ ] **10.5.1** Privacy policy address entered. Win32 products "must always have privacy policies". Answer Yes to accessing personal information.
- [ ] **10.5.2** Consent is opt-in before personal information goes to a third party, and can be withdrawn. Check the AI preview, and that automatic sorting is off by default and can be turned off.
- [ ] **10.5.3** Mail contains other people's personal information. Ask the lawyer how the consent rule applies when a user sends a message to an AI provider.
- [ ] **10.5.4** Personal information is sent using modern cryptography. TLS is always verified. The database is not encrypted by Sortwren.
- [ ] **11.16** Live generative AI is disclosed in the listing, and "This product incorporates generative AI features" is ticked.
- [ ] **11.16** The app gives users "a means ... to report inappropriate content to the developer". **Do not submit until the app has this.**
- [ ] **10.2.4** The description begins by saying that an email account is required and that AI features need a key from a third-party provider.
- [ ] **10.2.7** The user can uninstall cleanly. The listing says to remove accounts first.
- [ ] **10.3.1** Certification notes include a working test mail account with synthetic mail, and a limited AI key. Revoke both afterwards.
- [ ] **10.1** Name, description and screenshots are accurate. Screenshots use sample data and say so.
- [ ] Age rating questionnaire, category, at least one screenshot and a 1:1 logo.
- [ ] MSIX: `.msix` uploaded, `runFullTrust` explained, certification kit passed.
- [ ] EXE: versioned address, silent switch `/S` (capital S), every executable signed, installed once with `/S` on a clean machine while offline.

## Smoke test

Use the downloaded release file on a clean machine, with a test account that holds only synthetic mail.

1. Install. No security warning appears on macOS. On Windows the publisher name is correct, though SmartScreen may warn until the certificate builds a reputation.
2. Open the app. The window appears, resizes to 900 by 600 and follows light and dark mode.
3. Add an account with an app password. Quit and reopen. The account still connects.
4. Sign in with Google and Microsoft, if configured.
5. Read an HTML message. Remote images are blocked, and "load images" shows them. A link opens in the browser, not in the app.
6. Send a message with an attachment to yourself. It arrives once and opens correctly. Undo send works.
7. Archive, undo, then delete. The server shows the same state.
8. Go offline. Synced mail still opens and search still works. Reconnect. Queued changes reach the server.
9. Ask for a summary. The preview names the provider and shows the text, and nothing is sent before you confirm. The AI log lists the request.
10. Receive mail in the background. A notification appears.
11. Install over the previous version. Accounts, mail and settings are kept.
12. Remove the account. Its password is gone from the system's credential store.

## Rollback

Installed copies cannot be recalled, so the fix is always a newer version.

1. **Stop new installs.** On GitHub, mark the release as a pre-release or return it to draft. In Partner Center, submit the previous package again, or make the product unavailable. This does not change what people already have.
2. **Do not tell people to reinstall an older version** if the bad release changed the database. An older app may not open a newer one. Check `PRAGMA user_version` in both versions first.
3. **Release a fix.** Revert the change on `main`, raise the version and tag it. The Store only updates to a higher version. Never move a tag or replace a published file.
4. **If a credential leaked**, revoke it first: the Apple certificate or API key, the Azure client secret, or the OAuth client. Revoking a Developer ID certificate can stop people installing or opening apps already signed with it, so check with Apple first.
5. Say what failed, what is safe and what to do next in the release notes.
