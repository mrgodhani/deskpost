# Security policy

## Supported versions

Sortwren has not been released yet, so only the newest code on `main` gets security fixes. After the first release, only the newest release will. A fix is always a new version, never a patch for an older one.

## Report a vulnerability

**Please do not open a public issue, pull request or discussion about it.**

Open the [Security tab](https://github.com/mrgodhani/sortwren/security) of this repository and choose **Report a vulnerability**. Only you and the maintainer can see the report.

If you cannot use GitHub, write to [support@sortwren.email](mailto:support@sortwren.email). Say only that you have a security report, and leave out the details. I will answer with a way to send them.

Please include:

- what an attacker could do, and what they need for it
- the steps to reproduce it, or a small example
- the version or commit, your operating system, and how you installed Sortwren
- the mail provider or AI provider, if it matters

Use made-up mail. Never include real messages, passwords, app passwords or AI keys, also not in screenshots or logs.

## What happens next

Sortwren is maintained by one person, so I cannot promise a response time. I will tell you whether I can reproduce the problem and whether I plan to fix it.

Please keep the details private until a fix is out. I will then publish a security advisory on GitHub, and name you in it if you want. There is no bug bounty.

## What counts

Anything that breaks a promise the app makes is worth a report, for example:

- **Email content:** a message that runs a script, leaves its sandboxed frame, or loads remote images without the user asking
- **Secrets:** a mail password, an AI key or the database key in the database, a log, an error or the interface
- **Stored mail:** mail written to disk unencrypted, or a database that opens without its key
- **Connections:** a mail or AI connection that accepts a certificate it should refuse
- **AI requests:** mail sent to an AI provider without the preview or the opt-in for automatic sorting, or a message that makes AI send, move or delete mail
- **Updates:** a way to make Sortwren install something that I did not sign, or check for updates without being allowed to
- **Builds:** a way to change what a release contains, through the workflows or a dependency

The full list is under "Rules that must hold" in [docs/architecture.md](docs/architecture.md).

## What does not count

- **Someone who can already use the computer as you, or malware running there.** The encryption does not protect against that. See the [privacy details](docs/privacy-details.md).
- **The relaxed certificate check for a mail bridge on the same computer,** such as Proton Mail Bridge. It is meant to work this way. A way to use it for any other server does count.
- **Sensitive details that Sortwren fails to recognise before an AI request.** It can miss some, which is why there is a preview. Please report these as ordinary issues, with made-up details.
- **Problems in the service of a mail or AI provider.** Report those to the provider.
- **A known advisory in a dependency,** unless you can show that it affects Sortwren. Automatic checks look for these.

## When you test

Use your own computer, your own accounts and mail that you made up. Do not read or change other people's data, and do not attack or overload the servers of mail providers, AI providers or anyone else.
