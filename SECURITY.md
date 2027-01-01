# Security policy

## Supported versions

Only the newest release of Deskpost gets security fixes. A fix is always a new version, never a patch for an older one.

Up to version 0.1.1 the app was called Sortwren. Those versions get no fixes and do not update to Deskpost, so please install Deskpost instead.

## Report a vulnerability

**Please do not open a public issue, pull request or discussion about it.**

Open the [Security tab](https://github.com/mrgodhani/deskpost/security) of this repository and choose **Report a vulnerability**. Only you and the maintainer can see the report.

If you cannot use GitHub, write to [support@deskpost.email](mailto:support@deskpost.email). Say only that you have a security report, and leave out the details. I will answer with a way to send them.

Please include:

- what an attacker could do, and what they need for it
- the steps to reproduce it, or a small example
- the version or commit, your operating system, and how you installed Deskpost
- the mail provider, AI provider or agent, if it matters

Use made-up mail. Never include real messages, passwords, app passwords, AI keys or an agent's key, also not in screenshots or logs.

## What happens next

Deskpost is maintained by one person, so I cannot promise a response time. I will tell you whether I can reproduce the problem and whether I plan to fix it.

Please keep the details private until a fix is out. I will then publish a security advisory on GitHub, and name you in it if you want. There is no bug bounty.

## What counts

Anything that breaks a promise the app makes is worth a report, for example:

- **Email content:** a message that runs a script, leaves its sandboxed frame, or loads remote images without the user asking
- **Secrets:** a mail password, an AI key or the database key in the database, a log, an error or the interface
- **Stored mail:** mail written to disk unencrypted, or a database that opens without its key
- **Connections:** a mail or AI connection that accepts a certificate it should refuse
- **Deskpost's own AI requests:** mail sent to an AI provider without the preview or the opt-in for automatic sorting, or a message that makes Deskpost's own AI send, move or delete mail
- **Agent access:** see the next part
- **Updates:** a way to make Deskpost install something that I did not sign, or check for updates without being allowed to
- **Builds:** a way to change what a release contains, through the workflows or a dependency

The full list is under "Rules that must hold" in [docs/architecture.md](docs/architecture.md).

### Agent access

An AI agent on the same computer, such as Claude Code, can search, read and organise mail and write drafts, if the user turned agent access on, added the agent and gave it a level in an account. The Mac app and the `.deb` have it. This is what it adds to attack:

- **A Unix socket** in a folder that only the user can open. Deskpost listens there only while agent access is on and the app is open. There is no network port.
- **The helper `deskpost-mcp`,** which the agent starts. It reads the agent's key from the environment variable `DESKPOST_AGENT_KEY`, never from an argument, and passes the agent's calls to the app.
- **The key of each agent.** Deskpost keeps only its SHA-256. The key itself is in the agent's own settings file, in plain text, and in the terminal's history if the command was pasted there.
- **Mail as input to an agent.** A message can contain text that tries to give an agent instructions.

These count:

- a program that connects while agent access is off, without a valid key, or as another user of the computer
- an agent that reads or changes mail beyond the level it was given, or before the user agreed to it for that account
- sign-in mail or a detail that Deskpost recognises and that reaches an agent all the same, through any tool
- a draft by an agent with Bcc, with a file, or with recipients the agent chose for a reply
- anything that an agent sends
- a read or a change that is missing from the list of what agents did
- an agent's key in the database, a log, an error or the arguments of the helper
- anything else that the settings list under "What no agent can do", and a way past the limits on how much an agent may search, read and change

## What does not count

- **Someone who can already use the computer as you, or malware running there.** The encryption does not protect against that. Such a program can also read an agent's key in the agent's settings file and use it. See the [privacy details](docs/privacy-details.md).
- **The relaxed certificate check for a mail bridge on the same computer,** such as Proton Mail Bridge. It is meant to work this way. A way to use it for any other server does count.
- **Sensitive details that Deskpost fails to recognise before a request of its own AI.** It can miss some, and the preview is there to catch them. Please report these as ordinary issues, with made-up details.
- **Sign-in mail or a sensitive detail that Deskpost fails to recognise before an agent reads it.** It can miss some, and for agents there is no preview. Please report these as ordinary issues too, with made-up mail.
- **A message that talks an agent into something within the level you gave it.** Deskpost limits what an agent can do. It cannot stop a message from trying. If the agent then does something beyond its level, that counts.
- **What an agent or the company behind it does with mail it was given.** Deskpost cannot see or control that.
- **Problems in the service of a mail or AI provider, or in an agent.** Report those to the provider or to the agent's maker.
- **A known advisory in a dependency,** unless you can show that it affects Deskpost. Automatic checks look for these.

## When you test

Use your own computer, your own accounts and mail that you made up. Do not read or change other people's data, and do not attack or overload the servers of mail providers, AI providers or anyone else.
