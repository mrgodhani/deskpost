# Privacy details

Last updated 1 January 2027

This page explains the [privacy policy](https://sortwren.email/privacy) in more detail: what Sortwren stores, each connection it makes, how agent access works, and what stays behind when you delete something. "I" means Meet Godhani, who publishes Sortwren.

## What is stored on your computer

**In an encrypted database:**

- messages and attachments that have synced, folder names, and the names and addresses found in your mail
- a search index, drafts, messages waiting to be sent, and snoozed conversations
- categories, the reasons for them, sorting rules, signatures and settings
- account and server names
- the AI log, described below
- if you use agent access: the agents you added, what each may do, and the list of what agents did, all described under "AI agents on your computer"
- whether or not you use agent access: a note for each conversation on whether Sortwren recognised sign-in mail in it, such as a code, a sign-in link or a password reset, and a note for each message on whether it recognised a detail such as a card number. Sortwren makes these notes on your computer, in every version of the app, and sends nothing for them. They are what it goes by when it holds mail back from an agent

**In your system's credential store:** your mail passwords, your AI keys and the key to the database. They are never written to the database or to logs. An agent's key is not among them: Sortwren keeps only its SHA-256, in the database, and the key itself is in the agent's own settings.

**If you use the Linux snap,** these passwords and keys are in an encrypted file beside the database instead. The secret that opens it comes from your system's keyring. Using the keyring directly would need a permission that also opens the passwords of other apps.

**Outside the database:** the position of the window, and a folder that your system's web component makes for itself. Attachments you save are ordinary files, and they are not encrypted.

### What the encryption does, and what it does not

The key is made on your computer. Without the key, a copy of the database file, for example in a backup, shows only encrypted data.

This does not protect against someone who can use your computer as you, or against malicious software running there. Use a login password and your computer's disk encryption as well. Backup software may copy stored passwords and keys too, and some systems copy them between your devices or a work network, depending on how they are set up.

**If the key is lost, nobody can open the database, and I cannot restore it.** This can happen when a login password is reset or the file is moved to another computer. Once you add your accounts again, mail that is still at your provider is downloaded again, as far back as Settings says. That is 90 days unless you change it. Drafts, messages waiting to be sent, categories you chose, rules, signatures, settings and the AI log are lost. So are the agents you added, what each may do, and the list of what agents did. An agent has to be added again and gets a new key. If you start over in Sortwren, the old file stays on your computer until you delete it or erase everything.

### If someone gets into your credential store

Your credential store holds the key to the database, your mail passwords and your AI keys. Someone who gets into it can sign in to your mail and use your AI keys at your cost. If they also have a copy of the database, they can read everything in it. Sortwren cannot notice this.

An agent's key is not in the credential store. It is in the agent's own settings file, in plain text. Someone who can read that file as you can do what that agent may do, while Sortwren is open and agent access is on: read and change mail up to the agent's level, and never send. What they did is in the list of what agents did, under the agent's name.

If you think it has happened:

1. **Cancel the passwords and keys first, from a device you trust.** Delete the app password on your mail provider's site, or change your password if you did not use an app password. Delete the AI keys on the AI provider's site.
2. **Make the computer safe.** Remove any malicious software and change your login password before you type a new mail password or AI key on it. If you use agent access, turn it off in Sortwren until the computer is safe.
3. **Erase everything on this computer,** in Sortwren's Settings. This deletes the old passwords and keys, and makes a new key for the database. Drafts, messages waiting to be sent, categories you chose, rules, signatures, settings and the AI log are lost. So are your agents, their access and the list of what agents did, and every agent's key stops working.
4. **Add your accounts again,** with new passwords and new AI keys. Mail that is still at your provider is downloaded again. Add an agent again only when the computer is safe.

This does not take back what someone has already copied, or what an agent has already read. A copy of the old database can still be opened with the old key.

### Notifications and the clipboard

Notifications are on unless you turn them off in Settings. When one conversation has new mail or comes back from snooze, a notification shows its subject and the name or address of the person who started it. For several, it shows only how many. Your system may display notifications on the lock screen and keep them in its history.

What you copy goes to your system's clipboard, where other apps may be able to read it.

## Every connection the app makes

| When | Who receives it | What they receive |
| --- | --- | --- |
| Your mail syncs, or you act on it | Your mail provider | Your sign-in details, requests for your mail, and changes such as read, archived or deleted. Where they are missing, folders for archived, deleted or junk mail are made in your mailbox |
| You send mail | Your mail provider, then the recipients | The message and its attachments. Bcc recipients are not shown to the others. Where your provider does not keep a copy of sent mail by itself, Sortwren adds one to your mailbox |
| You ask AI about a conversation or for the text of a new message | The AI provider you chose | The request, which you can read in full first, and your key |
| Automatic AI sorting is on for an account | The AI provider you agreed to for it | Parts of conversations that got new mail, without asking each time. See "Automatic AI sorting" below |
| You check an AI key, or open an AI provider in Settings for which a key is saved | That AI provider | The key |
| Remote images load | The servers that hold them, often the sender's | Your IP address and the full address of the image, which often tells the sender that you opened the message. Sortwren sends no cookies and does not say which page the request came from |
| You unsubscribe | The sender, or a company working for them | See below |
| You open a link | That website | Whatever your browser sends |
| An agent that you added searches or reads mail | The agent on your computer, and from there the company behind it | What it searched for and read, with the details that Sortwren recognises replaced, and without a preview. Sortwren makes no connection for this: the agent connects to Sortwren on your computer. See "AI agents on your computer" below |
| Sortwren checks for an update, when you ask or automatically if you allowed it, and downloads it on a Mac. Not in versions from the Microsoft Store or the Snap Store | GitHub | A request for the update file, with the name Sortwren |

**Encrypted connections.** Connections to your mail provider and to AI providers are encrypted, and Sortwren checks the server's certificate. The exception is a mail bridge on your own computer, such as Proton Mail Bridge, which uses a certificate of its own.

**While the app is open,** it stays connected to your mail provider and checks for new mail in the background.

**The one connection the app accepts** is from an agent on your computer, and only while agent access is on. It uses no network port and cannot be reached from another computer.

**Remote images** are blocked until you load them for a message or turn on automatic loading in Settings. Some senders use image addresses without encryption, which others on your network could read. An image address can also lead on to another server.

**Unsubscribing** works in the way the sender supports. Sortwren either sends a request to the sender's address, opens the sender's web page in your browser, or prepares an email for you to send. The address often contains a code that identifies you to the sender.

**IP addresses and connections.** Every service you connect to can see your IP address. To find a server, your system looks up its name, usually through your internet provider or network. It may also check a server's certificate with the company that issued it. Connections that Sortwren makes for mail, remote images and unsubscribing do not use a proxy, even if your system has one set. AI requests and updates use the proxy set in macOS or Windows. On Linux they use only one that is set in environment variables.

**On Windows,** Microsoft's WebView2 component displays the app. Microsoft says that it collects diagnostic data and receives reports when it crashes. Windows has a setting for optional diagnostic data. The [Microsoft Privacy Statement](https://www.microsoft.com/privacy/privacystatement) applies.

**Where you get the app.** Each service has its own policy: [GitHub](https://docs.github.com/en/site-policy/privacy-policies/github-general-privacy-statement), the [Microsoft Store](https://www.microsoft.com/privacy/privacystatement) and the [Snap Store](https://canonical.com/legal/data-privacy/snap-store).

## What an AI request contains

This part and the next are about Sortwren's own AI. What an agent is given is described under "AI agents on your computer".

Before a request is sent, Sortwren shows the provider, the model and a summary of what will be sent. You can open the full text. Nothing is sent until you confirm.

A request about a conversation contains text from it, the names of its senders and recipients, dates, subjects and the names of attachments. For a summary or a reply it also contains your name, and for a reply your instruction. For a category it contains the names and descriptions of your categories. Sortwren's own AI is never sent the attachments themselves.

A request for the text of a new message contains your instruction, your name, today's date, the subject, the names of the people in To, and whether your account has a signature. It does not contain their addresses as such, the people in Cc and Bcc, your signature, what you have already written in the message, or any of your stored mail.

### Automatic AI sorting

It is off by default. You turn it on for each account and for one provider, and mail never goes to another provider instead. While it is on, mail that arrives in that account is sent without showing you the request, unless you, your rules or Sortwren's own sorting have already put it in a category. Earlier messages of the same conversation can go with it, and so do the names and descriptions of your categories. A conversation that Sortwren recognises as being about sign-in codes or passwords is left out. It ends when you turn it off or remove that provider's key.

Sortwren's own AI never sends, deletes or archives mail. Automatic sorting only puts a conversation in a category, which you can change. An agent that you added is different: it can archive, move and mark mail if you gave it that level, and it can never send.

### What is hidden first

Sortwren replaces these details with placeholders on your computer, where it recognises them. This applies to automatic sorting too.

- **Always:** card numbers, bank accounts, identity numbers such as a passport number, dates of birth, passwords, keys, sign-in codes, and the parts of links that may give access to something.
- **Unless you turn it off in Settings:** email addresses and phone numbers.
- **Not hidden:** names, postal addresses, health details and everything else.

Sortwren finds these details by their form and by the words next to them, in English and French. **It can miss some,** so read the full text before you send anything sensitive.

### The AI log

Sortwren keeps a list of the requests that carried mail or asked for a new message, on your computer only. Each entry has the text that was sent, the original subject of the conversation or new message, the time, the provider and model, the size of the request, and any error. The subject is kept as it was, with nothing hidden. Entries stay until you clear the list, remove the account or erase everything.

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

## AI agents on your computer

An agent is an AI program that runs on your computer and works for you, such as Claude Code, Codex or Cursor. With agent access, an agent that you added can search, read and organise your mail and write drafts, through tools that Sortwren offers over the Model Context Protocol (MCP). An agent cannot send mail.

Agent access is in the Mac app and in the `.deb` package for Linux. No other package of Sortwren has it, and nothing listens there.

### Off until you turn it on

Agent access is off until you turn it on. While agent access is off, nothing listens. When you turn it on, Sortwren waits for agents on this computer while it is open.

You add each agent yourself and give it a name. A new agent has no access to any account. For each agent and each account you choose one level, and each includes the ones before:

- **"No access"**
- **"Read":** see which accounts it may use, search conversations, read a conversation as plain text with its category and the reason for it, list your categories, and see the names and sizes of attachments
- **"Read and organise":** also mark read or unread, favourite, archive, move to the inbox or to Trash, snooze, and put a conversation in a category that exists. It can undo its own changes
- **"Read, organise and draft":** also write a new draft, a reply or a reply to all, and change a draft it wrote until you open it

The first time an agent gets a level in an account, Sortwren asks you. You can pause an agent, make a new key for it, remove it or turn agent access off at any time. Each takes effect at once and ends the agent's connections.

### What no agent can do

These are fixed in the app. No level and no setting changes them.

- Send mail, or schedule it
- Delete mail for good
- Unsubscribe, load remote images or open links
- Read or change mail in Junk
- Read what is in attachments, or attach files
- Set Bcc, or choose who a reply goes to
- Change categories, rules, accounts or settings
- Read your passwords or keys
- Reach an account before you agree to it

An agent also cannot save a file, write a forward, change a message that is waiting to be sent, or see or change a draft that you wrote or have opened. Only you send a draft that an agent wrote. The draft says which agent wrote it until you send or discard it. A reply quotes the original message when you send it, and the agent is not given that quote.

### Where the mail goes, and what Sortwren cannot control

There is no preview of what an agent reads. Sortwren does not show you mail before an agent gets it.

What an agent reads goes on to the company that runs the agent's model, under that company's terms. Sortwren sends that company nothing itself. It does not know which company that is, sets no privacy control there and cannot see where the mail goes. It cannot stop the agent from passing the mail on with its other tools. The controls that Sortwren sets on its own AI requests do not reach that company, and neither do your AI keys.

Sortwren controls only what it hands to the agent and what it lets the agent change.

A message can contain text that tries to give an agent instructions. Such text can be in a part of a message that you do not see in the window. Sortwren tells every agent that mail is written by other people and is not to be followed. Sortwren limits what the agent can then do. It cannot stop the attempt. An agent that follows such a message can still do only what its level allows, and only as much as the limits below allow.

A message may contain other people's information. Give an agent access to an account only if you are allowed to share its mail in this way.

### What an agent is given

- The plain text of a message, never its HTML. For a message that came without plain text, the text is made from its HTML, and can hold words that the window does not show you. Characters that cannot be seen are removed, and nothing is loaded from the internet.
- The names and addresses of senders and recipients, dates and subjects.
- The category of a conversation and the reason for it, and the names of your categories.
- The names and sizes of attachments, never what is in them.

A long message is given in parts, and a long conversation over several calls.

### What is held back or replaced first

Sortwren does this on your computer, before an agent gets anything, where it recognises the mail:

- **Held back whole:** a conversation with a sign-in code or link, a password reset, a password or a key. An agent cannot find it, read it, change it or answer it. A search tells the agent that such mail is never included, and not how many conversations were held back.
- **Replaced with a placeholder:** card numbers, bank accounts, identity numbers such as a passport number, dates of birth, passwords, keys, sign-in codes, and the parts of links that may give access to something. This applies to the text, the subject, the names of people and the names of attachments. Nothing is put back afterwards.
- **Not hidden:** Email addresses and phone numbers are not hidden from an agent, whatever you set for Sortwren's own AI. Without them an agent could not search by sender or write a draft to someone. Names, postal addresses, health details and everything else are given too.

**Sortwren can miss some of these.** It finds them by their form and by the words next to them, in English and French. This is what that means:

- For Sortwren's own AI you can read the full text first, except with automatic AI sorting. For an agent there is no preview, so nothing catches a miss.
- An agent that can also browse could ask a site for a password reset and read the mail if Sortwren misses it.
- A search can confirm a detail that the agent already knows or guesses whole. An agent's words match whole words only, so it cannot spell out a detail piece by piece.
- An agent's search words do not find a message in which a detail is replaced, other than the end of a link. This also holds for words after `from:`, `to:` and `subject:`. Such a message is found only without words, by account, folder, category or date, and is then given with the detail replaced.
- Hiding the end of a link does not stop words from finding the message, also a word that stands in the hidden part, if the agent guesses it whole. Nearly all mail has such a link.

### Limits

These are fixed too. They bound what a message that misleads an agent can make it do.

- In any 10 minutes an agent can make at most 60 searches, read 200 conversations, change 500 and write or change 50 drafts.
- After 2,000 changed conversations it can change nothing more until you have opened the list of what agents did.
- When more than 10,000 entries in that list are new since you last opened it, no agent can search, read, change or draft until you open it. An agent can still undo its own changes.
- A search gives at most 50 conversations a page, and a change takes at most 50 conversations a call.

### What Sortwren stores for agent access

All of it is in the encrypted database, on your computer only:

- **Each agent:** the name you gave it, the SHA-256 of its key, not the key itself, whether you paused it, when you added it and when it was last used. The name that an agent's program gives for itself is not stored or shown.
- **Access:** the level of each agent in each account, and when you agreed to it.
- **The list of what agents did,** described below.
- **Counts for the limits:** how many searches, reads, changes and drafts each agent made, and when.
- **Notes on your mail:** for each conversation, whether Sortwren recognised it as one to hold back, and for each message, whether a detail in it is replaced for agents. Sortwren looks at your mail on your computer to make these notes, and sends nothing for it.
- **On a draft:** the name of the agent that wrote it, and when you first opened it.

### The list of what agents did

Sortwren lists every search, read, change, undo and draft of an agent, and most calls that it refused once it knew the agent and had taken the call up. Refusals of one kind within 10 minutes are one entry with a count. While agents wait for you to open the list, refusals of one kind are counted on one entry however far apart they are. Some refusals leave no entry: a wrong key, a paused agent, agent access being off, Sortwren closing, installing an update or erasing everything, a problem with the mail file, too many calls waiting, too many agents connected, or an id from before you erased everything. Two calls are not listed at all, answered or refused: the one for the accounts an agent may use, and the one for your categories. Sortwren only counts connections with a wrong key, and shows that count in the settings until it closes. An entry is stored before the agent gets its answer. Each entry has the time, the agent's name, the account, and the conversations with their subjects as they were, with nothing hidden. An entry keeps the subject also after you delete the conversation. For a search it has the words and filters and how many conversations were given. For a read it has how many details were replaced. For a change it has what changed, and whether it was undone. For a refusal it has the reason.

It does not hold the text that was handed over. For a read, "Show what was handed over" builds the conversation again from the mail as it is now, with the recognised details replaced, and says how many messages that call handed over. A message that arrived later is in it too.

The list keeps about 10,000 entries. Past that the oldest are dropped, with two exceptions. A change that can still be undone stays until its 24 hours are over. An entry that is new since you last opened the list stays until you open it. Opening the list counts every entry up to then as seen, also the ones further down that were not on the screen. The entries stay until you clear the list, remove the account or erase everything.

A change can be undone for 24 hours, from the list or by the agent itself. Undo puts back each conversation that has not changed again in the same way since. Clearing the list undoes nothing and ends these offers.

### The key

Each agent has a key of its own, made on your computer. Sortwren shows it once, inside the command or the block of settings that you copy, and keeps only its SHA-256.

- The key is then in the agent's own settings file, in plain text. If you pasted the command into a terminal, it is in the terminal's history too. Copying puts it on your system's clipboard.
- Any program that runs as you and can read those can use the key.
- The key tells Sortwren which agent is calling, so that you can stop one agent. What keeps other users of your computer out is the socket described next.
- "Make a new key" ends the old key at once.

### The connection

The agent starts a small helper program that comes with Sortwren, `sortwren-mcp`, and gives it the key in an environment variable, so the key is not in the list of running programs while the agent works. The command for Claude Code or Codex that you paste once carries the key as an argument: for the moment that command runs, other users of your computer can see it in that list. The helper passes the agent's calls to the running app over a Unix socket: a file in a folder that only your user account can open. Sortwren checks that the program on the other side runs as you.

- Sortwren makes no connection for agents and listens on no network port. Another computer cannot reach the socket.
- It is not encrypted on the way, because it never leaves your computer.
- Sortwren must be open. The helper does not start it, and it holds no mail, no password and no key of Sortwren's.
- Nothing about your use of agents is sent to me or to anyone else by Sortwren.

## What stays when you delete something

- **Remove an account.** This deletes its mail, drafts and unsent messages from your computer, its entries in the AI log, and its saved password. It also deletes every agent's access to the account, your agreement to it, and the account's entries in the list of what agents did. A draft that an agent wrote there goes with the other drafts. Sorting rules stay, also those that name its senders, until you delete them. So do attachments you saved. Mail on the server is not affected. If you once started over with a new database, the older file still holds the account's mail, and its old password may still be saved. Erase everything to delete both.
- **Remove an agent.** This ends its key, its connections and its access. Its drafts stay, and so do its entries in the list of what agents did, with its name. The key in an agent's own settings stays behind and opens nothing. You can delete it there, and from your terminal's history.
- **Clear the list of what agents did.** This removes every entry, for all agents. It undoes nothing, and no change in the list can be undone afterwards.
- **Erase everything on this computer,** in Settings. This deletes your accounts, mail, drafts, rules, settings, saved passwords and AI keys, mail files that were set aside, and the key to the database. It deletes every agent, the SHA-256 of its key, its access, your agreements, the list of what agents did and what Sortwren counted and noted for agents. Erasing leaves agent access off. Copies of the old database can then no longer be opened, unless a backup also has a copy of the old key. If something cannot be deleted, Sortwren tells you. Attachments you saved, the position of the window and the web component's folder stay. So do a new, empty database and its key, which Sortwren needs to go on working. The key in each agent's own settings file stays too, and opens nothing.

None of this reaches what has left your computer. It does not take back what an agent has already read. What the company behind the agent received stays with that company.

**Before you uninstall Sortwren, erase everything in Settings.** Uninstalling may leave the database, its key or stored passwords behind, depending on your system. A key that stays behind can still open a copy of the database, for example from a backup on the same computer. You can also delete the app password on your mail provider's site.

**If you use the snap,** your system may keep a snapshot of its data after you remove it, usually for about a month. The snapshot has the encrypted database but not the file with the passwords and keys, so the snapshot alone does not have what is needed to open your mail.
