# Changelog

## 0.2.0

### Changes you need to act on

- Sortwren is now called Deskpost, and it is a separate app. Sortwren does not update to it, and Deskpost takes over no mail, drafts, settings or agents. Install Deskpost and add your accounts again. Keep Sortwren until you have what you need from it, and send or cancel its scheduled messages first (#83)

### New

- Draft a new message with AI (#77)

### Fixed

- Keep a message's formatting when one style nests too deeply (#79)

### Which file to download

- **Mac:** the file that ends in `.dmg`, for macOS 13.3 or later, on Apple silicon and Intel. If you have Deskpost already, you can also update in Settings, under About.
- **Debian and Ubuntu:** the file that ends in `.deb`, for Ubuntu 22.04 or later on a 64-bit Intel or AMD computer. It needs GNOME Keyring or KWallet. On Ubuntu 22.04 it has to be GNOME Keyring, because KWallet there is too old. If you have Deskpost already, install it over that.
- **Windows:** there is no version for Windows yet.

Please report problems at https://github.com/mrgodhani/deskpost/issues, without private mail in them.

## 0.1.1

This version fixes faults found since the first release. Your mail, accounts and settings stay as they are.

### Fixed

- **Mail stays when a server renumbers a folder.** If a mail server numbered a folder anew during a check, mail could leave the inbox and later be deleted from Sortwren, or take the read state of another message. Sortwren now notices this and reads the folder again.
- **New mail is announced even if a check is cut off.** Before, it could be in the inbox without a notification. If you turned on automatic AI sorting for the account, this mail is now sent for sorting too.
- **Agents stay out while Sortwren quits.** If "Erase everything" failed in that time, an agent you had added could connect again until Sortwren was closed.
- **Removing an account leaves nothing of it in the window.** A new message no longer starts from the removed account. A message open in the composer that would be sent from it is closed and erased with it, and the dialog now says so.
- **Dialogs stay open while their work runs,** such as when you save a rule, delete a category or turn on automatic AI sorting.
- **Unsubscribe names the right sender.** Before, it could name someone else in the conversation.
- **Actions are offered only where they do something.** Mail that is only in Sent no longer offers Archive, Mark as junk or Snooze, and only conversations in the inbox can be snoozed. If an action changes nothing, Sortwren says so and the conversation stays open.
- **A new draft is in Drafts as soon as it is saved.** Before, it was missing until you closed the composer.
- **The line about what agents did goes away** once you have opened the list, also if you leave Settings right after.

### Changed

- **Settings say less.** Notes are shorter, and details that few people need are folded. Before you let an agent read an account or turn on automatic AI sorting, Sortwren now also says that it can miss some sign-in mail.
- **Move to Inbox in more places.** Archived mail in Favourites or a search now offers it. The command palette also has Move to Inbox, Delete for good and Bring back now, when they apply.
- **After Delete in Favourites or a search, the next conversation opens,** and so is marked as read.

### Which file to download

- **Mac:** the file that ends in `.dmg`, for macOS 13.3 or later, on Apple silicon and Intel. If you have 0.1.0, you can also update in Settings, under About.
- **Debian and Ubuntu:** the file that ends in `.deb`, for Ubuntu 22.04 or later on a 64-bit Intel or AMD computer. It needs GNOME Keyring or KWallet. On Ubuntu 22.04 it has to be GNOME Keyring, because KWallet there is too old. If you have 0.1.0, install it over that.
- **Windows:** there is no version for Windows yet.

Please report problems at https://github.com/mrgodhani/sortwren/issues, without private mail in them.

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
