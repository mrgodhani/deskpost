# Privacy policy (draft)

> **Draft. Not legal advice and not ready to publish.** A lawyer must review this, and the owner must replace every item in [square brackets]. It describes the design in `PRODUCT.md` and `docs/architecture.md`. Check it against the finished app before each release.

Effective date: [date]

Sortwren is a desktop mail app published by Meet Godhani ("we"). Contact: the project's [GitHub issues](https://github.com/mrgodhani/sortwren/issues), which are public.

## In short

- Your mail is kept in an encrypted database on your computer. We do not run a server that receives it.
- We do not receive your mail, passwords, AI keys or usage data.
- Sortwren connects to your mail provider. It connects to other services only for the reasons listed below.
- AI is optional. It reads an email only when you ask, unless you turn on automatic AI sorting for an account.
- We do not train AI models on your mail, sell your data or show adverts.

## What is stored on your computer

- **In a database file:** messages and attachments that have synced, contact names and addresses found in them, drafts, the outbox, categories, rules, settings, account and server names, and the AI log.
- **In your operating system's credential store:** mail passwords, AI keys and the key to the database. They are never written to the database or to logs.
- **In the Linux snap, in an encrypted file instead:** the same passwords and keys. A snap gets no access to your system's keyring, because that would open the passwords of other apps to it too. The file `passwords.keyring` is beside the database. The secret that opens it comes from your system's keyring.

**Sortwren encrypts the database.** The key is made on your computer and kept in your operating system's credential store, or in the encrypted file described above. A copy of the file alone, for example in a backup, cannot be read.

This does not protect against someone who can use your computer as you, or against malicious software running there. Attachments you save and notifications are outside the database. We recommend a login password and your computer's disk encryption as well. Backup software may copy stored credentials too, and some systems can copy them between your devices or a work network, depending on how they are set up.

**If the key is lost, nobody can open the database, and we cannot restore it.** This can happen when a login password is reset or the file is moved to another computer. Mail that is still at your provider is downloaded again. Drafts, messages waiting to be sent, categories you chose, rules, settings and the AI log are lost. If you then start over in Sortwren, the old file stays on your computer until you delete it or erase all local data.

Notifications are passed to your operating system, which may display them on the lock screen and keep them in its history. You can turn them off in Sortwren.

## What leaves your computer

| When                                      | Who receives it                              | What they receive                                                                       |
| ----------------------------------------- | -------------------------------------------- | --------------------------------------------------------------------------------------- |
| Mail syncs or you act on it               | Your mail provider                           | Your sign-in details, and changes such as read, archived or deleted                     |
| You send mail                             | Your mail provider, then the recipients      | The message and its attachments. Bcc recipients are not shown to the others             |
| You use an AI feature                     | The AI provider you chose                    | The text shown in the preview, under your own key                                       |
| Automatic AI sorting is on for an account | The AI provider you agreed to for it         | Text of the conversation that got new mail, without a preview each time                 |
| You check an AI key or list models        | That AI provider                             | The key                                                                                 |
| You load remote images                    | The servers hosting them, often the sender's | Your IP address, and that the message was opened. No cookies or referring page are sent |
| You use one-click unsubscribe             | The address the sender gave                  | The unsubscribe request and your IP address                                             |
| You open a link                           | That website, in your browser                | Whatever your browser sends                                                             |

Remote images are blocked unless you load them for a message or change the setting. Every service you connect to can see your IP address.

On Windows, the interface uses Microsoft's WebView2 component, which is part of Windows 11. Microsoft's own terms cover it. If you install from the Microsoft Store, Microsoft handles your data under its privacy statement and may give us summary figures such as install counts.

## AI features

AI stays unavailable until you add your own key for OpenAI, Anthropic, Google Gemini or OpenRouter and confirm that provider's conditions. They are about your account with the provider, which Sortwren cannot check, and it asks again for each new key.

- **You see it first.** Before a request, Sortwren shows the provider, the model and the full text to be sent. Nothing is sent until you confirm.
- **Automatic sorting is the exception.** It is off by default and set for each account. You agree to one provider, and mail never goes to another one instead. While it is on, mail that arrives in that account and that your rules do not sort is sent without a preview. Earlier messages in the same conversation can go with it. A conversation that Sortwren recognises as being about sign-in codes or passwords is left out. It ends if you remove that provider's key. Each request is recorded in the AI log. You can turn it off at any time.
- **Hiding details.** Before a request, Sortwren replaces the details below with placeholders where it recognises them. This happens on your computer, also for automatic sorting.
  - Always: card numbers, bank accounts, identity numbers such as a SIN or passport number, dates of birth, passwords, keys, sign-in codes, and the parts of links that may give access to something.
  - Unless you turn it off in Settings: email addresses and phone numbers.
  - Still sent: names, postal addresses, health details and all other content. Attachments are never sent, but their names are.

  Sortwren finds these details by their form and by the words next to them, in English and French. It can miss some, so read the preview before you send.
- **The AI log** keeps a copy of what was sent, on your computer only. You can clear it.
- **AI never sends, deletes or moves mail.** It suggests. With automatic sorting on, it also puts a conversation in a category without asking, which you can change.

The message you send may contain other people's information. Make sure you are allowed to share it.

Your use of a provider is between you and that provider. On every request Sortwren sets the privacy controls that the provider offers: OpenAI and Gemini are told not to store the request, and OpenRouter is told to use only services that do not collect data and that offer zero retention. Anthropic offers no such control for a single request.

**These controls have limits.** Sortwren cannot see or change your account settings with a provider, which may allow it to use your data. Providers may also keep data for a time to detect abuse, even when told not to store it. When we last checked, on 26 and 27 December 2026:

- **OpenAI** kept abuse-monitoring logs for up to 30 days. It did not train on API data unless the account had opted in, but said it may use some customers' content to train safety classifiers, without an opt-in. Sortwren therefore asks you to confirm that your organisation has Zero Data Retention or Modified Abuse Monitoring.
- **Anthropic** deleted API data within 30 days, or kept flagged content for up to 2 years. It did not train on it by default.
- **Google Gemini** kept abuse logs for 55 days on paid projects. On its unpaid tier, and in its Contributor Tier, content is used to improve its products and may be read by people. Its terms ask users to be 18 or older and rule out consumer use. Sortwren therefore asks you to confirm active billing outside that tier, your age and use for work, and stores only that you confirmed.
- **OpenRouter** passes requests to other companies, whose policies differ. Some may keep data to prevent abuse unless you choose "ZDR only" in your OpenRouter account.

Read the provider's current policy before you use it.

## Your choices

- **Remove an account** in Settings to delete its local mail, its entries in the AI log and its stored sign-in details. Mail on the server is not affected.
- **Erase all local data** in Settings. This also deletes the key to the database, so older copies of it on this computer can no longer be opened with it.
- **Remove an AI key**, turn off automatic sorting or clear the AI log at any time.

Before you uninstall, erase all local data in Settings. Uninstalling may leave the database or stored credentials behind, depending on your system. A key that stays behind can still open a copy of the database, for example from a backup on the same computer.

**If you use the snap:** your system may keep a snapshot of the data of a snap that is removed, usually for about a month. The snapshot has the encrypted database, but not the file with the passwords and keys. So your mail in it cannot be opened from the snapshot alone. If you want to keep drafts, send them to yourself before you remove the snap.

We hold no copy of your mail, so we cannot look it up, export it, correct it or delete it for you. To use your rights over data held by your mail or AI provider, contact them.

## If you contact us

If you write to us, we receive your address and what you send, and use it to reply. We keep it for [period]. Please do not send us private mail. [Add the legal basis, your rights and the authority to complain to.]

## Children

Sortwren is not intended for anyone under [18]. [Lawyer: confirm the age. Google's Gemini terms bar apps likely to be used by under-18s.]

## Changes

We will change this page when Sortwren changes how it handles data, and update the date above. [Say how people will be told. Sortwren has no way to announce changes by itself.]
