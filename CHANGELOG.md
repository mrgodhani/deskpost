# Changelog

## 0.1.0

The first release of Sortwren, a free and open-source mail app that sorts your mail on your own computer and says why each message is where it is.

### What it does

- **Sorts your inbox.** Rules on your computer put mail into categories such as Clients, Money and Travel, and each sorted message gives its reason. Your own choice always comes first.
- **Keeps mail with you.** Mail is in an encrypted database on your computer, where you can read and search it offline. There is no Sortwren server.
- **Has the everyday things.** Several accounts in one inbox, favourites, snooze, scheduled sending, a delay to call a message back, one-click unsubscribe, blocked remote images, keyboard shortcuts, and light and dark themes.
- **Uses AI only if you want it.** With your own key for OpenAI, Anthropic, Google Gemini or OpenRouter, Sortwren can summarise a conversation, draft a reply or suggest a category. You see each request before it is sent. Automatic AI sorting is the exception: it is off until you turn it on for an account, and then sends new, unsorted mail without a preview.
- **Lets your own AI agent help, within limits.** Agent access is off until you turn it on. An agent such as Claude Code, Codex or Cursor can then search, read and organise mail and write drafts in the accounts you choose. It cannot send. It reads without a preview, and what it reads goes to the company behind the agent, under that company's terms. Sortwren lists what each agent read and changed.
- **Updates itself on a Mac.** Sortwren asks once whether it may check for new versions. The Linux package only tells you that there is one.

### Which file to download

- **Mac:** the file that ends in `.dmg`, for macOS 13.3 or later, on Apple silicon and Intel. So far, updating has been tried only on Apple silicon with macOS 27. If it does not work on your Mac, please report it.
- **Debian and Ubuntu:** the file that ends in `.deb`, for Ubuntu 22.04 or later on a 64-bit Intel or AMD computer. It needs GNOME Keyring or KWallet. On Ubuntu 22.04 it has to be GNOME Keyring, because KWallet there is too old.
- **Windows:** there is no version for Windows yet.

You do not need the other files. `SHA256SUMS` lets you check a download.

### Good to know

- **Mail providers.** Gmail, iCloud, Yahoo, AOL, Fastmail, Proton, Zoho, GMX and others that let mail apps sign in with a password. Some ask you to create an app password. Proton needs Proton Mail Bridge, which requires a paid Proton plan.
- **Not possible.** Outlook.com, Hotmail, Live, MSN and Microsoft 365 cannot be connected, because Microsoft does not let mail apps sign in with a password. There is no calendar.
- **Snoozed and scheduled mail** is handled only while Sortwren is open, or when you next open it.
- **Hidden details.** Before AI or an agent gets mail, Sortwren replaces details such as card numbers and passwords where it recognises them. It can miss some.

Please report problems at https://github.com/mrgodhani/sortwren/issues, without private mail in them.
