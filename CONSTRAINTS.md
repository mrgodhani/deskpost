# Constraints

Last reviewed: 2026-12-28 by @mrgodhani

What a change has to keep. Read this before writing code. If a check fails, fix the code: do not
raise a limit, skip a test or silence a checker to make the change pass. When a limit really has to
move, do it in a commit of its own that says why, and change the number in the check too.

## Floor

Looked for in the diff at review. There is no script for these yet.

- No new suppression comments, such as `@ts-ignore`, `eslint-disable` or `#[allow(...)]`, without a reason beside them
- No unfinished work: `todo!()`, `unimplemented!()`, an empty `catch {}`
- No skipped, deleted or easier tests without a reason in the commit message
- No secrets in the source
- No weaker limit in this file to make a change pass

## Performance budgets

A change that breaks one of these fails in CI.

### Mail database

There is one connection to the database, so everything else in the window waits while it works.
Checked by `pnpm check:speed`: a release build with 20,000 made-up messages, about 10 seconds once
it is built. The same test runs in a debug build with `cargo test --workspace`, where the limits are
wider and only catch work that grew out of hand.

| What | Budget | Measured | Why this number |
|---|---|---|---|
| Show a list, search it, or count unread mail | ≤ 50 ms | up to 8 ms | Feels immediate while typing |
| A page of an agent's search, with its entry in the list of what agents did | ≤ 50 ms | up to 12 ms | The window waits for it as for its own search |
| Store 50 messages | ≤ 100 ms | 38 ms | Sync does this again and again while the user works |
| Compare the flags of a whole folder | ≤ 30 ms | 7 ms | Done at every check of a folder, mostly without a difference |
| Sort the inbox again with 500 rules | ≤ 3,000 ms | 1,300 ms | Follows a changed rule, which is rare |
| Delete 600 conversations for good | ≤ 2,500 ms | 700 ms | The index is made anew, so that no deleted word stays in the file |
| Forget 3,000 messages the server no longer has | ≤ 2,500 ms | 590 ms | The same |
| Remove an account | ≤ 4,000 ms | 860 ms | The same |

Lists, searches, storing and flags are the slowest of 10 runs. The budgets leave room for slower
computers in CI, so a small slowdown passes. Look at the printed times when you change a query.

CI keeps the mail file in memory, because its disks are shared and the wait for them differs from run
to run. So it does not notice more waiting for the disk: run `pnpm check:speed` on a computer of your
own after a change to how or when the store writes.

### Interface

| What | Budget | Measured | Checked by | Why this number |
|---|---|---|---|---|
| Script loaded at start | ≤ 330 kB | 302 kB | `pnpm build && pnpm check:size` | Read and run before the window shows anything. 10% room: load a rare screen when it is opened |
| Styles | ≤ 50 kB | 46 kB | the same | The same |
| Text of a closed message in a conversation | ≤ 500 characters | 500 | `pnpm test tests/mail.test.ts` | One line shows. Long conversations froze with the whole text |
| Formatted messages loaded at once | those within 600 px of what is visible | the same | `pnpm test tests/mail.test.ts` | Each is a page of its own, and hundreds took over 10 seconds |

### Sync

Counted, not timed, against a scripted mail server: `cargo test -p sortwren sync`.

| What | Budget | Why |
|---|---|---|
| A new connection | looks only into the inbox, folders that wait for a change and folders never opened | Every folder is still checked each 5 minutes |
| "Sync now" | starts at once, on the same connection | It used to wait up to 8 seconds |
| A change in one account | wakes no other account | Each would connect again |
| First reading of a folder | lists it once, newest mail first | Today's mail shows within the first 50 messages |

### Agent access

Counted, not timed: `cargo test -p sortwren agents`.

| What | Budget | Why |
|---|---|---|
| While agent access is off | no listener, no socket and no task that waits for an agent | Off means that nothing waits for an agent. The task that notes which mail to hold back runs in every mailbox, on or off |

## Not covered

- **Lighthouse and web vitals.** They need a page at an address. Sortwren is a desktop app, and
  `pnpm dev` serves unbundled code with sample mail, so its numbers would say nothing about the app.
- **Replacing details for an agent.** A page of 50 search results and a conversation of 40,000
  characters, outside the database, so the window does not wait for it. Timed without a limit by
  `cargo test --release -p sortwren-ai --test performance -- --nocapture`: 15 to 34 ms for the page
  and 2 to 10 ms for the conversation on 2026-12-29. The budget is the owner's to set.
- **Erase everything.** About 16 seconds for 1.9 GB of mail. Making it faster is a decision about
  privacy, not only about speed.

## Exceptions

None. An exception names the rule, the path, the reason, an owner and the day it ends, at most 90
days ahead.
