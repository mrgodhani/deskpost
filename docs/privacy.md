# Privacy policy (draft)

> **Draft. Not legal advice and not ready to publish.** A lawyer must review this, and the owner must replace every item in [square brackets]. It describes the design in `PRODUCT.md` and `docs/architecture.md`. Check it against the finished app before each release.

Effective date: [date]

Sortwren is a desktop mail app published by Meet Godhani ("we"). Contact: the project's [GitHub issues](https://github.com/mrgodhani/sortwren/issues), which are public.

## In short

- Your mail is kept in a database on your computer. We do not run a server that receives it.
- We do not receive your mail, passwords, sign-in tokens, AI keys or usage data.
- Sortwren connects to your mail provider. It connects to other services only for the reasons listed below.
- AI is optional. It reads an email only when you ask, unless you turn on automatic AI sorting for an account.
- We do not train AI models on your mail, sell your data or show adverts.

## What is stored on your computer

- **In a database file:** messages and attachments that have synced, contact names and addresses found in them, drafts, the outbox, categories, rules, settings, account and server names, and the AI log.
- **In your operating system's credential store:** mail passwords, sign-in tokens and AI keys. They are never written to the database or to logs.

**Sortwren does not encrypt the database itself.** Anyone who can read your files can read it. We recommend turning on your computer's disk encryption. Backup software may copy the database, and some systems can copy stored credentials between your devices or a work network, depending on how they are set up.

Notifications are passed to your operating system, which may display them on the lock screen and keep them in its history. You can turn them off in Sortwren.

## What leaves your computer

| When                                      | Who receives it                              | What they receive                                                                       |
| ----------------------------------------- | -------------------------------------------- | --------------------------------------------------------------------------------------- |
| Mail syncs or you act on it               | Your mail provider                           | Your sign-in details, and changes such as read, archived or deleted                     |
| You send mail                             | Your mail provider, then the recipients      | The message and its attachments. Bcc recipients are not shown to the others             |
| You sign in with Google or Microsoft      | Google or Microsoft, in your browser         | What you enter on their page. Sortwren receives a token, not your password              |
| You use an AI feature                     | The AI provider you chose                    | The text shown in the preview, under your own key                                       |
| Automatic AI sorting is on for an account | The AI provider you agreed to for it         | The content of new mail needed to sort it, without a preview each time                  |
| You check an AI key or list models        | That AI provider                             | The key                                                                                 |
| You load remote images                    | The servers hosting them, often the sender's | Your IP address, and that the message was opened. No cookies or referring page are sent |
| You use one-click unsubscribe             | The address the sender gave                  | The unsubscribe request and your IP address                                             |
| You open a link                           | That website, in your browser                | Whatever your browser sends                                                             |

Remote images are blocked unless you load them for a message or change the setting. Every service you connect to can see your IP address.

On Windows, the interface uses Microsoft's WebView2 component, and the website installer downloads it if it is missing. Microsoft's own terms cover it. If you install from the Microsoft Store, Microsoft handles your data under its privacy statement and may give us summary figures such as install counts.

## AI features

AI stays unavailable until you add your own key for OpenAI, Anthropic, Google Gemini or OpenRouter.

- **You see it first.** Before a request, Sortwren shows the provider, the model and the full text to be sent. Nothing is sent until you confirm.
- **Automatic sorting is the exception.** It is off by default and set for each account. You agree to one provider, and mail never goes to another one instead. While it is on, new mail in that account may be sent without a preview. It ends if you remove that provider's key. Each request is recorded in the AI log. You can turn it off at any time.
- **Hiding details.** By default, Sortwren hides email addresses and phone numbers it recognises. It can miss some, and names and other content are still sent.
- **The AI log** keeps a copy of what was sent, on your computer only. You can clear it.
- **AI only suggests.** It never sends, deletes or moves mail.

The message you send may contain other people's information. Make sure you are allowed to share it.

Your use of a provider is between you and that provider. On every request Sortwren sets the privacy controls that the provider offers: OpenAI and Gemini are told not to store the request, and OpenRouter is told to use only services that do not collect data and that offer zero retention. Anthropic offers no such control for a single request.

**These controls have limits.** Sortwren cannot see or change your account settings with a provider, which may allow it to use your data. Providers may also keep data for a time to detect abuse, even when told not to store it. When we last checked, on 26 December 2026:

- **OpenAI** kept abuse-monitoring logs for up to 30 days. It did not train on API data unless the account had opted in, but said it may use some customers' content to train safety classifiers.
- **Anthropic** deleted API data within 30 days, or kept flagged content for up to 2 years. It did not train on it by default.
- **Google Gemini** kept abuse logs for 55 days on paid projects. On its unpaid tier, content is used to improve its products and may be read by people, so Sortwren refuses to use Gemini until you confirm that your key belongs to a project with billing, and asks again when you change the key. Sortwren cannot check this itself.
- **OpenRouter** passes requests to other companies, whose policies differ. Some may keep data to prevent abuse unless you choose "ZDR only" in your OpenRouter account.

Read the provider's current policy before you use it.

## Google user data

If you connect a Google account, Sortwren uses access to Gmail only to read, organise, send and delete your mail when you ask, and to provide the features described here. Gmail data stays on your computer unless you use an AI feature or another action listed above.

Sortwren's use and transfer of information received from Google APIs will adhere to the [Google API Services User Data Policy](https://developers.google.com/terms/api-services-user-data-policy), including the Limited Use requirements. Google user data is not used to train or improve general AI models. [Lawyer: confirm this against the AI features and each provider's terms.]

## Your choices

- **Remove an account** in Settings to delete its local mail, its entries in the AI log and its stored sign-in details. Mail on the server is not affected.
- **Erase all local data** in Settings.
- **Remove an AI key**, turn off automatic sorting or clear the AI log at any time.
- **Withdraw Google or Microsoft access** in your account's security settings with them.

Before you uninstall, remove your accounts in Sortwren. Uninstalling may leave the database or stored credentials behind, depending on your system.

We hold no copy of your mail, so we cannot look it up, export it, correct it or delete it for you. To use your rights over data held by your mail or AI provider, contact them.

## If you contact us

If you write to us, we receive your address and what you send, and use it to reply. We keep it for [period]. Please do not send us private mail. [Add the legal basis, your rights and the authority to complain to.]

## Children

Sortwren is not intended for anyone under [18]. [Lawyer: confirm the age. Google's Gemini terms bar apps likely to be used by under-18s.]

## Changes

We will change this page when Sortwren changes how it handles data, and update the date above. [Say how people will be told. Sortwren has no way to announce changes by itself.]
