import type { Address, Category, SortReason } from '../types'

/** Invented people, companies and messages. Shown only in the sample mailbox. */

export const SAMPLE_CATEGORIES: Category[] = [
  {
    id: 'clients',
    name: 'Clients',
    color: 'violet',
    description: 'People you work for or with, and anything about active projects.',
    position: 0,
  },
  {
    id: 'money',
    name: 'Money',
    color: 'green',
    description: 'Invoices, receipts, statements and payment notices.',
    position: 1,
  },
  {
    id: 'travel',
    name: 'Travel',
    color: 'teal',
    description: 'Bookings, tickets, itineraries and changes to them.',
    position: 2,
  },
  {
    id: 'personal',
    name: 'Personal',
    color: 'rose',
    description: 'Friends, family and home.',
    position: 3,
  },
  {
    id: 'newsletters',
    name: 'Newsletters',
    color: 'amber',
    description: 'Things you subscribed to and read when there is time.',
    position: 4,
  },
  {
    id: 'updates',
    name: 'Updates',
    color: 'slate',
    description: 'Automated notices from services, shops and couriers.',
    position: 5,
  },
]

export interface SampleThread {
  from: Address
  to?: Address[]
  subject: string
  /** Oldest first. A leading "> " marks a message written by the mailbox owner. */
  messages: string[]
  hoursAgo: number
  category: string | null
  reason?: Partial<SortReason>
  account?: 'work' | 'home'
  unread?: boolean
  favourite?: boolean
  files?: { filename: string; mimeType: string; size: number }[]
  newsletter?: boolean
  view?: 'inbox' | 'archive' | 'sent' | 'trash' | 'junk'
  html?: string
}

const p = (name: string, email: string): Address => ({ name, email })

const NEWSLETTER_HTML = `<div style="max-width:560px;margin:0 auto;padding:32px 24px;font-family:Georgia,serif;color:#222">
<h1 style="font-size:28px;line-height:1.2;margin:0 0 8px">Small tools, long projects</h1>
<p style="font-family:Arial,sans-serif;font-size:13px;color:#666;margin:0 0 24px">Fieldnotes Weekly, issue 118</p>
<p style="font-size:17px;line-height:1.6">A project log only works if writing in it takes less time than avoiding it. This week we look at three people who keep one, and what each of them leaves out.</p>
<h2 style="font-size:20px;margin:28px 0 8px">One line a day</h2>
<p style="font-size:17px;line-height:1.6">Marta builds stage sets. Her log is a single line per day, always written before lunch, and always about what changed her mind.</p>
<h2 style="font-size:20px;margin:28px 0 8px">The Friday page</h2>
<p style="font-size:17px;line-height:1.6">Idris writes nothing until Friday, then answers the same four questions. He says the fourth, <em>what am I pretending not to know</em>, does most of the work.</p>
<p style="font-size:17px;line-height:1.6"><a href="https://fieldnotes.example/118" style="color:#0b5cad">Read the full issue</a></p>
</div>`

export const SAMPLE_THREADS: SampleThread[] = [
  {
    from: p('Priya Nair', 'priya@nairlegal.example'),
    subject: 'Contract redline, clause 7',
    messages: [
      '> Hi Priya,\n\nThe redline looks close. Could you check the objection period in clause 7? I thought we had settled on something shorter.\n\nSam',
      'Hi Sam,\n\nTwo edits are left before we can sign. Clause 7.2 still gives both sides thirty days to object, and we agreed on fourteen. Clause 7.4 names the old company address.\n\nIf both look right to you, I will send the clean copy for signature this afternoon. You can reach me on +44 20 7946 0182 until five.\n\nPriya',
    ],
    hoursAgo: 0.6,
    category: 'clients',
    reason: { source: 'builtin', text: 'you have replied to this sender 14 times' },
    unread: true,
    favourite: true,
    files: [
      { filename: 'Services agreement v6 redline.pdf', mimeType: 'application/pdf', size: 284_112 },
    ],
  },
  {
    from: p('Halden Studio', 'accounts@haldenstudio.example'),
    subject: 'Invoice 2041 is due Friday',
    messages: [
      'Hello Sam,\n\nInvoice 2041 for 3,480.00 EUR is due this Friday. The PDF is attached for your records.\n\nIf it is already on its way, please ignore this note.\n\nHalden Studio',
    ],
    hoursAgo: 1.1,
    category: 'money',
    reason: { source: 'builtin', text: 'the subject mentions an invoice' },
    unread: true,
    files: [{ filename: 'Invoice-2041.pdf', mimeType: 'application/pdf', size: 96_400 }],
  },
  {
    from: p('Tomas Lind', 'tomas@northlight.example'),
    subject: 'Thursday call, new time',
    messages: [
      'Hi Sam,\n\nCould we move Thursday to 15:30? The rest of the agenda stays the same: scope, dates, and who signs off the copy.\n\nTomas',
    ],
    hoursAgo: 1.7,
    category: 'clients',
    reason: { source: 'rule', text: 'your rule sorts northlight.example here', ruleId: 1 },
    unread: true,
  },
  {
    from: p('Rail North', 'bookings@railnorth.example'),
    subject: 'Your booking to Leeds, Tuesday 07:12',
    messages: [
      'Your booking is confirmed.\n\nDeparts 07:12 on Tuesday from platform 4. Coach C, seat 41, window.\n\nYour ticket is attached. You can change it free of charge until 18:00 the day before.',
    ],
    hoursAgo: 2.4,
    category: 'travel',
    reason: { source: 'builtin', text: 'it confirms a booking' },
    files: [{ filename: 'Ticket RN-88214.pdf', mimeType: 'application/pdf', size: 41_900 }],
  },
  {
    from: p('Ines Moreau', 'ines.moreau@postbox.example'),
    subject: 'Photos from Sunday',
    messages: [
      'The one by the harbour is my favourite. Shall I print it for your mum?\n\nAlso, you left your blue scarf in the car.\n\nInes',
    ],
    hoursAgo: 19,
    category: 'personal',
    reason: { source: 'you', text: 'you put it there' },
    account: 'home',
    favourite: true,
    files: [
      { filename: 'harbour.jpg', mimeType: 'image/jpeg', size: 2_410_000 },
      { filename: 'pier.jpg', mimeType: 'image/jpeg', size: 1_980_000 },
    ],
  },
  {
    from: p('Fieldnotes Weekly', 'hello@fieldnotes.example'),
    subject: 'Issue 118: small tools, long projects',
    messages: [
      'A project log only works if writing in it takes less time than avoiding it. This week we look at three people who keep one, and what each of them leaves out.',
    ],
    hoursAgo: 21,
    category: 'newsletters',
    reason: { source: 'builtin', text: 'it was sent to a mailing list' },
    newsletter: true,
    html: NEWSLETTER_HTML,
  },
  {
    from: p('Northbank', 'no-reply@northbank.example'),
    subject: 'Your November statement is ready',
    messages: [
      'Your statement for November is ready to view in online banking.\n\nWe will never ask for your password by email.',
    ],
    hoursAgo: 23,
    category: 'money',
    reason: { source: 'builtin', text: 'the subject mentions a statement' },
    account: 'home',
  },
  {
    from: p('Oskar Weil', 'oskar@weilundpartner.example'),
    subject: 'Draft proposal v3',
    messages: [
      'Sam,\n\nI tightened the scope section and moved pricing to the last page. Please check that the second milestone is realistic before I send it on.\n\nOskar',
    ],
    hoursAgo: 46,
    category: 'clients',
    reason: { source: 'builtin', text: 'you have replied to this sender 6 times' },
    unread: true,
    files: [
      {
        filename: 'Proposal v3.docx',
        mimeType: 'application/vnd.openxmlformats-officedocument.wordprocessingml.document',
        size: 118_200,
      },
    ],
  },
  {
    from: p('Parcelway', 'tracking@parcelway.example'),
    subject: 'Delivered to your porch',
    messages: [
      'Your parcel was left in a safe place at 14:06.\n\nNot there? Tell us within 48 hours and we will look into it.',
    ],
    hoursAgo: 50,
    category: 'updates',
    reason: { source: 'builtin', text: 'it is an automated delivery notice' },
    account: 'home',
  },
  {
    from: p('Amara Osei', 'amara@fernhouse.example'),
    subject: 'Could you quote for a second phase?',
    messages: [
      'Hi Sam,\n\nThe first phase has gone down well here. Could you put together a rough quote for phase two by the end of next week? Same team, roughly twice the pages.\n\nNo need for detail yet. A range is fine.\n\nAmara',
    ],
    hoursAgo: 53,
    category: null,
    unread: true,
  },
  {
    from: p('Dana Whitlock', 'dana@northlight.example'),
    subject: 'Copy sign-off for the spring pages',
    messages: [
      'All approved except the returns page, where legal wants one more line. I will send it tomorrow.\n\nDana',
    ],
    hoursAgo: 70,
    category: 'clients',
    reason: { source: 'rule', text: 'your rule sorts northlight.example here', ruleId: 1 },
  },
  {
    from: p('Harbour Hotel', 'reservations@harbourhotel.example'),
    subject: 'Two nights from 14 January',
    messages: [
      'Thank you for booking with us.\n\nCheck-in is from 15:00 on 14 January. Breakfast is included. Free cancellation until 11 January.',
    ],
    hoursAgo: 75,
    category: 'travel',
    reason: { source: 'builtin', text: 'it confirms a booking' },
  },
  {
    from: p('Paperlane', 'receipts@paperlane.example'),
    subject: 'Receipt for order 7719',
    messages: [
      'Thanks for your order.\n\n2 x A5 dot grid notebook, 18.00 EUR\nDelivery, 3.50 EUR\nTotal, 21.50 EUR',
    ],
    hoursAgo: 96,
    category: 'money',
    reason: { source: 'builtin', text: 'it is a receipt' },
  },
  {
    from: p('The Slow Kitchen', 'letters@slowkitchen.example'),
    subject: 'Four soups for short days',
    messages: [
      'Celeriac and apple, black bean, leek and potato, and one that is mostly garlic. Recipes inside.',
    ],
    hoursAgo: 101,
    category: 'newsletters',
    reason: { source: 'builtin', text: 'it was sent to a mailing list' },
    newsletter: true,
    account: 'home',
  },
  {
    from: p('Leo Brandt', 'leo.brandt@postbox.example'),
    subject: 'Climbing on Saturday?',
    messages: ['The early slot is free at the wall, 9 to 11. Joana is in too. Shall I book three?'],
    hoursAgo: 118,
    category: 'personal',
    reason: { source: 'builtin', text: 'you have replied to this sender 22 times' },
    account: 'home',
  },
  {
    from: p('Cloudyard', 'no-reply@cloudyard.example'),
    subject: 'Maintenance on Sunday, 02:00 to 03:00 UTC',
    messages: [
      'Hosting in the west region will be unavailable for up to ten minutes during this window. You do not need to do anything.',
    ],
    hoursAgo: 126,
    category: 'updates',
    reason: { source: 'builtin', text: 'it is an automated notice' },
  },
  {
    from: p('Priya Nair', 'priya@nairlegal.example'),
    subject: 'Signed NDA for your files',
    messages: ['Countersigned copy attached. Nothing further needed from you.\n\nPriya'],
    hoursAgo: 190,
    category: 'clients',
    reason: { source: 'builtin', text: 'you have replied to this sender 14 times' },
    view: 'archive',
    files: [{ filename: 'NDA signed.pdf', mimeType: 'application/pdf', size: 152_000 }],
  },
  {
    from: p('Sam Okafor', 'sam@okafor.example'),
    to: [p('Tomas Lind', 'tomas@northlight.example')],
    subject: 'Notes from Monday',
    messages: [
      '> Hi Tomas,\n\nThree things from Monday: the launch moves to the 20th, Dana owns the copy, and I will send a revised plan by Wednesday.\n\nSam',
    ],
    hoursAgo: 98,
    category: null,
    view: 'sent',
  },
  {
    from: p('Prize Desk', 'winner@claims-desk.example'),
    subject: 'You have been selected',
    messages: ['Dear customer, your reward is waiting. Confirm your details within 24 hours.'],
    hoursAgo: 60,
    category: null,
    view: 'junk',
  },
]
