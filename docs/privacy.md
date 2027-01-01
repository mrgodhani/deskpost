# Privacy policy

Last updated 1 January 2027

This policy covers Deskpost, a free and open-source mail app, and its website, deskpost.email. Up to version 0.1.1 the app was called Sortwren. Meet Godhani, an individual in Canada, publishes both and is the person responsible for personal information. "I" means Meet Godhani.

For questions and requests about privacy, write to [support@deskpost.email](mailto:support@deskpost.email).

The [privacy details](https://deskpost.email/privacy-details) describe each connection, the encryption, what AI providers say and how agent access works. The [terms of use](https://deskpost.email/terms) are separate.

## In short

- Your mail is kept in an encrypted database on your computer. There is no Deskpost server.
- The app sends me nothing by itself: no mail, passwords, AI keys or usage data.
- Deskpost's own AI is off until you set it up. You confirm each of its requests, unless you turn on automatic AI sorting.
- An AI agent on your computer gets no mail until you turn agent access on, add the agent and give it an account. What it then reads has no preview, and it goes to the company behind the agent.
- I do not sell personal information, show adverts, or use your mail to train AI models.

## What stays on your computer

Deskpost uses this only to work as your mail app, for the AI features you use and for the agents you add:

- **In an encrypted database:** your synced mail and attachments, contacts found in your mail, drafts, rules, settings, a log of AI requests, the agents you added with what each may do, the list of what agents did, and a note on which mail Deskpost would hold back from an agent. It makes that note whether or not you use agents.
- **In your system's credential store:** your mail passwords, your AI keys and the key to the database. The Linux snap keeps them in an encrypted file instead.

The log of AI requests holds the text that was sent and the original subject of the conversation or new message, with nothing hidden in the subject. It stays until you clear it, remove the account or erase everything.

The encryption does not protect against someone who can use your computer as you. Attachments you save are ordinary files. If the key is lost, I cannot restore the database.

## What leaves your computer

- **Your mail provider** receives your sign-in details, the mail you send, and changes such as read, archived or deleted.
- **The people you write to** receive the mail you send.
- **Your AI provider** receives mail as described below. It also receives your key: with every request, when you check the key, and when you open that provider in Settings.
- **Senders and the companies working for them** can learn that you opened a message if you load its remote images, which are blocked by default. If you unsubscribe, they receive that request.
- **An AI agent that you added** is given the mail it searches and reads, in the accounts you chose for it. From the agent it goes to the company that runs the agent's model. See "AI agents on your computer" below.
- **Websites** receive what your browser sends when you open a link.
- **Microsoft** receives diagnostic data on Windows, from the WebView2 component that displays the app.
- **GitHub** receives a request when Deskpost checks for updates: when you ask, or automatically if you allow it. The request contains nothing about you or your mail. Versions from the Microsoft Store and the Snap Store do not do this.
- **The service you download the app from** (GitHub, the Microsoft Store or the Snap Store) handles your data under its own policy.

Every service you connect to can see your IP address. Connections to mail and AI providers are encrypted.

## AI features

This part is about Deskpost's own AI: summaries, drafts of replies and new messages, and categories. An agent you add is a different thing, described in the next part.

Deskpost's own AI works only with your own key for OpenAI, Anthropic, Google Gemini or OpenRouter, and only after you confirm that provider's conditions.

**What a request contains:** text from the conversation, names, dates, subjects and the names of attachments. Depending on the task, it also contains your name, your instruction or your categories. A request for a new message has no text from your mail: it contains your instruction, your name, the date, the subject, the names of the people in To, and whether the message has a signature. Deskpost's own AI is never sent the attachments themselves.

**When you ask,** Deskpost shows a summary of the request, and you can open the full text. Nothing is sent until you confirm.

**Automatic AI sorting** is off by default, and you turn it on for each account. New mail that is not yet sorted then goes to the provider you agreed to, without showing you the text first. Earlier messages of the conversation can go with it. You can turn it off at any time.

**What is hidden first:** card and bank numbers, identity numbers, dates of birth, passwords, keys and sign-in codes, where Deskpost recognises them. Email addresses and phone numbers are hidden too, unless you turn that off. It can miss some, especially in languages other than English and French. Names, postal addresses, health details and everything else are sent.

**The provider's own terms apply** to what it receives. It may keep data for a time, for example to detect abuse, and your account settings may allow it to use your data. Deskpost cannot see or change that. The [privacy details](https://deskpost.email/privacy-details#providers) say what each provider states.

A message may contain other people's information. Send it to AI only if you are allowed to share it.

## AI agents on your computer

An agent is an AI program that runs on your computer and works for you, such as Claude Code, Codex or Cursor. With agent access, an agent that you added can search, read and organise your mail and write drafts. An agent cannot send mail. Agent access is in the Mac app and in the `.deb` package for Linux. No other package of Deskpost has it.

**Agent access is off until you turn it on.** You then add each agent yourself. For each agent and each account you choose one of "No access", "Read", "Read and organise" and "Read, organise and draft". A new agent has no access, and Deskpost asks you before an agent first gets an account. You can pause an agent, remove it or turn agent access off at any time. That takes effect at once.

**There is no preview of what an agent reads.** Deskpost does not show you mail before an agent gets it. This is different from Deskpost's own AI, which shows you each request when you ask. Automatic AI sorting, if you turn it on, also sends without a preview.

**Where the mail goes.** What an agent reads goes on to the company that runs the agent's model, under that company's terms. Deskpost sends that company nothing itself. It does not know which company that is, sets no privacy control there and cannot see where the mail goes. It cannot stop the agent from passing the mail on with its other tools. Deskpost controls only what it hands to the agent and what it lets the agent change.

**What an agent is given:** the text of messages, the names and addresses of senders and recipients, dates, subjects, your categories and the reason a conversation is in one, and the names and sizes of attachments. It is never given what is in an attachment, and never mail in Junk.

**What is held back or replaced first,** where Deskpost recognises it:

- A conversation with a sign-in code or link, a password reset, a password or a key is held back whole.
- Card and bank numbers, identity numbers, dates of birth, passwords, keys, sign-in codes and the parts of links that may give access are replaced.

Email addresses and phone numbers are not hidden from an agent, whatever you set for Deskpost's own AI. Without them an agent could not search by sender or write a draft to someone. Names, postal addresses, health details and everything else are given too.

**Deskpost can miss some of these.** It recognises them by their words in English and French and by their form. Because there is no preview, nothing catches a miss. An agent that can also browse could ask a site for a password reset and read the mail if Deskpost misses it. A search can confirm a detail that the agent already knows or guesses whole. The [privacy details](https://deskpost.email/privacy-details#agents) say more.

**A message can try to give an agent instructions.** Mail is written by other people, and a message can hold text that is meant for an agent. Such text can be in a part of a message that you do not see in the window. Deskpost limits what the agent can then do. It cannot stop the attempt. Whatever a message says, an agent cannot send mail, delete it for good, unsubscribe, load remote images, open links, or change your accounts, rules or settings. How much it can search, read and change in 10 minutes is limited.

**What Deskpost keeps about agents,** in the encrypted database: each agent's name, the SHA-256 of its key, not the key itself, what it may do in each account, the list of what agents did, and what it counts and notes to keep the limits and to hold mail back. The list has every search with its words, every read, change, undo and draft, and most calls that Deskpost refused once it knew the agent, with the time, the agent, the account where there is one and the subjects of the conversations. A call with a wrong key, from a paused agent, or made while agent access is off or while Deskpost closes, installs an update or erases everything is refused without an entry. So is a refused call for the agent's accounts or categories. Subjects are kept as they were, with nothing hidden. The list stays until you clear it, remove the account or erase everything. The list keeps about 10,000 entries. Past that the oldest are dropped, except a change that can still be undone, which stays until its 24 hours are over, and except entries that are new since you last opened the list. Opening it counts every entry up to then as seen. When more than 10,000 are new, agents can search, read, change and draft nothing until you open it. An agent can still undo its own changes. You can undo an agent's change from the list for 24 hours.

**The key.** Deskpost shows an agent's key once, in the command you copy. After that the key is in the agent's own settings file and, if you pasted the command, in your terminal's history. Any program that runs as you and can read those can use the key.

**The connection.** The agent connects to Deskpost on your computer, through a small helper program and a socket that only your user account can open. It is not encrypted on the way, because it never leaves your computer. Deskpost makes no connection to anyone for this. Nothing about your use of agents is sent to me or to anyone else by Deskpost.

A message may contain other people's information. Give an agent access to an account only if you are allowed to share its mail in this way.

## If you write to me

- **What I receive:** your name, your address and what you write. Please do not send private mail, passwords or keys. "Report this answer" in the app prepares an email for you to check and send. It names the AI provider, model and task, and not the answer or your mail.
- **Why I use it:** to answer you and to fix problems in Deskpost, never for newsletters or advertising.
- **Who handles it:** [Cloudflare, Inc.](https://www.cloudflare.com/privacypolicy/) forwards the message and keeps its sender, recipient and subject for about a month. [Google LLC](https://policies.google.com/privacy) hosts the mailbox, a Gmail account. I share it with no one else, unless the law requires it or I need it for legal advice or a legal claim.
- **How long I keep it:** once a month, I delete conversations whose last message is more than 12 months old. I keep one longer only while the law requires it or I need it for a legal claim. Google may take about 2 months to remove deleted mail, and up to 6 months from its backups.
- **How it is protected:** I give no one else the sign-in to the mailbox. If someone gets in who should not, I tell the people affected and the authorities where the law requires it.

You do not have to give me anything, but I cannot answer without an address. No decision about you is made by automated means.

[GitHub issues](https://github.com/mrgodhani/deskpost/issues) are public, so never post anything private there.

## Figures from the stores

A store may show me crash reports, and figures such as the number of installations. I use them only to fix and improve Deskpost, and I delete any copies I keep within 30 days.

## The website

The website sets no cookies, has no analytics and loads nothing from other companies. [Netlify, Inc.](https://www.netlify.com/privacy/) hosts it, and your requests reach it through [Cloudflare, Inc.](https://www.cloudflare.com/privacypolicy/) They receive your IP address and the pages you ask for, to deliver the website and keep it secure, and may keep them in their logs. Netlify names no fixed period. If a page fails to load, your browser may also send Cloudflare a report of the error.

## Legal basis and other countries

**Where the law asks for a legal basis,** it is my legitimate interest in answering you, in fixing and improving Deskpost, and in running the website. For privacy requests, it is my legal duty to answer them.

**Cloudflare, Google and Netlify are in the United States.** What they receive may be stored outside your country, where authorities may be able to obtain it under local law. [Cloudflare](https://www.cloudflare.com/privacypolicy/), [Google](https://policies.google.com/privacy/frameworks) and [Netlify](https://www.netlify.com/privacy/) explain which legal safeguards they use for this.

## Your choices and rights

**In the app** you can see your mail, the log of AI requests and the list of what agents did. You can remove an account or an AI key, turn off AI sorting, pause or remove an agent, turn agent access off, and choose "Erase everything on this computer". Do that before you uninstall Deskpost. The [privacy details](https://deskpost.email/privacy-details#what-stays) say what stays behind, such as attachments you saved.

**I hold no copy of your mail.** For data held by your mail or AI provider, or by the company behind an agent, contact them.

**For what I hold,** write to support@deskpost.email. You can ask me to:

- show you what I hold, or give you a copy
- tell you how I used it and who received it
- correct it or delete it
- limit how I use it

I reply within 30 days. If I need longer or cannot do it, I tell you why within that time.

**You can object at any time** to my use of your information, for reasons that concern you. I then stop, unless the law allows or requires me to go on.

**To complain,** write to me first if you like. I confirm it within 30 days and tell you the result. You can also turn to the privacy authority where you live.

## Age

Deskpost is not intended for anyone under 18. If you believe that someone younger has written to me, tell me. I will look into it and delete the message, unless the law requires me to keep it.

## Changes

Before Deskpost changes how it handles information, I update this policy, the [privacy details](https://deskpost.email/privacy-details), or both. I change the date of each page I update, and say so in the notes of the release. The app does not announce changes by itself.
