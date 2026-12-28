# Privacy details

Last updated 28 December 2026

This page explains the [privacy policy](https://sortwren.email/privacy) in more detail: what Sortwren stores, each connection it makes, and what stays behind when you delete something. "I" means Meet Godhani, who publishes Sortwren.

## What is stored on your computer

**In an encrypted database:**

- messages and attachments that have synced, folder names, and the names and addresses found in your mail
- a search index, drafts, messages waiting to be sent, and snoozed conversations
- categories, the reasons for them, sorting rules, signatures and settings
- account and server names
- the AI log, described below

**In your system's credential store:** your mail passwords, your AI keys and the key to the database. They are never written to the database or to logs.

**If you use the Linux snap,** these passwords and keys are in an encrypted file beside the database instead. The secret that opens it comes from your system's keyring. Using the keyring directly would need a permission that also opens the passwords of other apps.

**Outside the database:** the position of the window, and a folder that your system's web component makes for itself. Attachments you save are ordinary files, and they are not encrypted.

### What the encryption does, and what it does not

The key is made on your computer. Without the key, a copy of the database file, for example in a backup, shows only encrypted data.

This does not protect against someone who can use your computer as you, or against malicious software running there. Use a login password and your computer's disk encryption as well. Backup software may copy stored passwords and keys too, and some systems copy them between your devices or a work network, depending on how they are set up.

**If the key is lost, nobody can open the database, and I cannot restore it.** This can happen when a login password is reset or the file is moved to another computer. Once you add your accounts again, mail that is still at your provider is downloaded again, as far back as Settings says. That is 90 days unless you change it. Drafts, messages waiting to be sent, categories you chose, rules, signatures, settings and the AI log are lost. If you start over in Sortwren, the old file stays on your computer until you delete it or erase everything.

### If someone gets into your credential store

Your credential store holds the key to the database, your mail passwords and your AI keys. Someone who gets into it can sign in to your mail and use your AI keys at your cost. If they also have a copy of the database, they can read everything in it. Sortwren cannot notice this.

If you think it has happened:

1. **Cancel the passwords and keys first, from a device you trust.** Delete the app password on your mail provider's site, or change your password if you did not use an app password. Delete the AI keys on the AI provider's site.
2. **Make the computer safe.** Remove any malicious software and change your login password before you type a new mail password or AI key on it.
3. **Erase everything on this computer,** in Sortwren's Settings. This deletes the old passwords and keys, and makes a new key for the database. Drafts, messages waiting to be sent, categories you chose, rules, signatures, settings and the AI log are lost.
4. **Add your accounts again,** with new passwords and new AI keys. Mail that is still at your provider is downloaded again.

This does not take back what someone has already copied. A copy of the old database can still be opened with the old key.

### Notifications and the clipboard

Notifications are on unless you turn them off in Settings. When one conversation has new mail or comes back from snooze, a notification shows its subject and the name or address of the person who started it. For several, it shows only how many. Your system may display notifications on the lock screen and keep them in its history.

What you copy goes to your system's clipboard, where other apps may be able to read it.

## Every connection the app makes

| When | Who receives it | What they receive |
| --- | --- | --- |
| Your mail syncs, or you act on it | Your mail provider | Your sign-in details, requests for your mail, and changes such as read, archived or deleted. Where they are missing, folders for archived, deleted or junk mail are made in your mailbox |
| You send mail | Your mail provider, then the recipients | The message and its attachments. Bcc recipients are not shown to the others. Where your provider does not keep a copy of sent mail by itself, Sortwren adds one to your mailbox |
| You ask AI about a conversation | The AI provider you chose | The request, which you can read in full first, and your key |
| Automatic AI sorting is on for an account | The AI provider you agreed to for it | Parts of conversations that got new mail, without asking each time. See "Automatic AI sorting" below |
| You check an AI key, or open an AI provider in Settings for which a key is saved | That AI provider | The key |
| Remote images load | The servers that hold them, often the sender's | Your IP address and the full address of the image, which often tells the sender that you opened the message. Sortwren sends no cookies and does not say which page the request came from |
| You unsubscribe | The sender, or a company working for them | See below |
| You open a link | That website | Whatever your browser sends |
| Sortwren checks for an update, when you ask or automatically if you allowed it, and downloads it on a Mac. Not in versions from the Microsoft Store or the Snap Store | GitHub | A request for the update file, with the name Sortwren |

**Encrypted connections.** Connections to your mail provider and to AI providers are encrypted, and Sortwren checks the server's certificate. The exception is a mail bridge on your own computer, such as Proton Mail Bridge, which uses a certificate of its own.

**While the app is open,** it stays connected to your mail provider and checks for new mail in the background.

**Remote images** are blocked until you load them for a message or turn on automatic loading in Settings. Some senders use image addresses without encryption, which others on your network could read. An image address can also lead on to another server.

**Unsubscribing** works in the way the sender supports. Sortwren either sends a request to the sender's address, opens the sender's web page in your browser, or prepares an email for you to send. The address often contains a code that identifies you to the sender.

**IP addresses and connections.** Every service you connect to can see your IP address. To find a server, your system looks up its name, usually through your internet provider or network. It may also check a server's certificate with the company that issued it. Connections that Sortwren makes for mail, remote images and unsubscribing do not use a proxy, even if your system has one set. AI requests and updates use the proxy set in macOS or Windows. On Linux they use only one that is set in environment variables.

**On Windows,** Microsoft's WebView2 component displays the app. Microsoft says that it collects diagnostic data and receives reports when it crashes. Windows has a setting for optional diagnostic data. The [Microsoft Privacy Statement](https://www.microsoft.com/privacy/privacystatement) applies.

**Where you get the app.** Each service has its own policy: [GitHub](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement), the [Microsoft Store](https://www.microsoft.com/privacy/privacystatement) and the [Snap Store](https://canonical.com/legal/data-privacy/snap-store).

## What an AI request contains

Before a request is sent, Sortwren shows the provider, the model and a summary of what will be sent. You can open the full text. Nothing is sent until you confirm.

A request contains text from the conversation, the names of its senders and recipients, dates, subjects and the names of attachments. For a summary or a reply it also contains your name, and for a reply your instruction. For a category it contains the names and descriptions of your categories. Attachments themselves are never sent.

### Automatic AI sorting

It is off by default. You turn it on for each account and for one provider, and mail never goes to another provider instead. While it is on, mail that arrives in that account is sent without showing you the request, unless you, your rules or Sortwren's own sorting have already put it in a category. Earlier messages of the same conversation can go with it, and so do the names and descriptions of your categories. A conversation that Sortwren recognises as being about sign-in codes or passwords is left out. It ends when you turn it off or remove that provider's key.

AI never sends, deletes or archives mail. Automatic sorting only puts a conversation in a category, which you can change.

### What is hidden first

Sortwren replaces these details with placeholders on your computer, where it recognises them. This applies to automatic sorting too.

- **Always:** card numbers, bank accounts, identity numbers such as a passport number, dates of birth, passwords, keys, sign-in codes, and the parts of links that may give access to something.
- **Unless you turn it off in Settings:** email addresses and phone numbers.
- **Not hidden:** names, postal addresses, health details and everything else.

Sortwren finds these details by their form and by the words next to them, in English and French. **It can miss some,** so read the full text before you send anything sensitive.

### The AI log

Sortwren keeps a list of the requests that carried mail, on your computer only. Each entry has the text that was sent, the original subject of the conversation, the time, the provider and model, the size of the request, and any error. The subject is kept as it was, with nothing hidden. Entries stay until you clear the list, remove the account or erase everything.

## What the AI providers do with a request

**What Sortwren tells them.** With every request, Sortwren tells OpenAI and Google Gemini not to store it for later use. It tells OpenRouter to use only services that it lists as not collecting data and as offering zero retention. Anthropic offers no such control for a single request.

**These controls have limits.** Sortwren cannot see or change your account with a provider, and its settings may allow the provider to use your data. Providers may also keep data to detect abuse, even when told not to store it.

Sortwren therefore asks you to confirm some conditions before you use a provider. Below are those conditions, and what each provider said when I last read its pages, on 27 December 2026. Providers change their terms, so read the current ones before you use a provider.

### OpenAI

- **How long it keeps requests:** normally up to 30 days, to detect abuse, and longer where the law or the protection of its services requires it.
- **Training:** it does not train its models on this data unless the owner of the account has agreed to share it. It says that it may use what some customers send to train and test its safety systems, without asking them.
- **What you confirm:** sharing is off, and your organisation has Zero Data Retention or Modified Abuse Monitoring. OpenAI has to approve these, so they may not be open to you.
- **Its own pages:** [how your data is used](https://help.openai.com/en/articles/5722486-how-your-data-is-used-to-improve-model-performance), [data controls](https://developers.openai.com/api/docs/guides/your-data)

### Anthropic

- **How long it keeps requests:** normally up to 30 days. For some of its most capable models, which it calls Covered Models, it is at least 30 days. If its safety checks flag something, it may keep the content for up to 2 years and safety scores for up to 7 years. It may keep data longer where the law requires it or to enforce its rules.
- **Training:** it does not train on this data by default. The exceptions are feedback you send it and data you allow it to use.
- **What you confirm:** you have not allowed Anthropic to use your account's data for training.
- **Its own pages:** [storage](https://privacy.claude.com/en/articles/7996866-how-long-do-you-store-my-organization-s-data), [training](https://privacy.claude.com/en/articles/7996868-is-my-data-used-for-model-training), [Covered Models](https://support.claude.com/en/articles/15425695-covered-models)

### Google Gemini

- **How long it keeps requests:** 55 days, to detect abuse. Google employees may review content that was flagged.
- **Training:** without active billing, it uses content to improve its products, and people may read it, except in the European Economic Area, Switzerland and the United Kingdom. It does the same for some models in its Contributor Tier.
- **What you confirm:** your project has active billing and is outside that tier, you are 18 or older, and you use it for work. Google's terms say that the service is not for consumer use.
- **Its own pages:** [terms](https://aistudio.google.com/docs/terms), [abuse monitoring](https://aistudio.google.com/docs/usage-policies), [Contributor Tier](https://aistudio.google.com/docs/logs-policy)

### OpenRouter

OpenRouter passes requests to other companies, whose policies differ.

- **How long it keeps requests:** it says that it does not store requests or answers unless you allow it in your account, with two exceptions. It screens requests for child sexual abuse material and may keep what is flagged. And for some services listed as zero retention, OpenRouter or the service may keep requests and answers to prevent abuse, unless you choose "ZDR only" in your OpenRouter account.
- **Other use:** it keeps details such as the size of each request, and sorts a small sample into anonymous topics.
- **What you confirm:** the use of your requests and answers by OpenRouter is off in your account's privacy settings.
- **Its own pages:** [data collection](https://openrouter.ai/docs/guides/privacy/data-collection), [zero retention](https://openrouter.ai/docs/guides/features/zdr)

## What stays when you delete something

- **Remove an account.** This deletes its mail, drafts and unsent messages from your computer, its entries in the AI log, and its saved password. Sorting rules stay, also those that name its senders, until you delete them. So do attachments you saved. Mail on the server is not affected. If you once started over with a new database, the older file still holds the account's mail, and its old password may still be saved. Erase everything to delete both.
- **Erase everything on this computer,** in Settings. This deletes your accounts, mail, drafts, rules, settings, saved passwords and AI keys, mail files that were set aside, and the key to the database. Copies of the old database can then no longer be opened, unless a backup also has a copy of the old key. If something cannot be deleted, Sortwren tells you. Attachments you saved, the position of the window and the web component's folder stay. So do a new, empty database and its key, which Sortwren needs to go on working.

**Before you uninstall Sortwren, erase everything in Settings.** Uninstalling may leave the database, its key or stored passwords behind, depending on your system. A key that stays behind can still open a copy of the database, for example from a backup on the same computer. You can also delete the app password on your mail provider's site.

**If you use the snap,** your system may keep a snapshot of its data after you remove it, usually for about a month. The snapshot has the encrypted database but not the file with the passwords and keys, so the snapshot alone does not have what is needed to open your mail.
