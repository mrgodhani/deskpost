---
name: Deskpost
description: A calm three-column mail app where everything arrives in its place and one violet marks what matters.
colors:
  app: "#f7f7f8"
  surface: "#ffffff"
  raised: "#ffffff"
  sunken: "#f3f3f5"
  hover: "#f0f0f3"
  active: "#e7e7ec"
  selected: "#ececfa"
  line: "#e4e4e9"
  line-strong: "#cfcfd7"
  field-line: "#8a8c98"
  ink: "#1c1d21"
  ink-2: "#4b4d57"
  ink-3: "#63656f"
  accent: "#5b5fc7"
  accent-hover: "#4d51b6"
  accent-ink: "#4a4eb8"
  accent-soft: "#ececfa"
  on-accent: "#ffffff"
  mark: "#5b5fc7"
  mark-fold: "#a7abf0"
  danger: "#b4232c"
  danger-soft: "#fdeeee"
  warn: "#8a5300"
  warn-soft: "#fdf3e0"
  ok: "#1a7346"
  ok-soft: "#e9f6ee"
  star: "#b47700"
  violet: "#6a5fd0"
  blue: "#2f73d6"
  teal: "#12848a"
  green: "#2b8a4e"
  amber: "#b47a00"
  orange: "#cc5a1b"
  rose: "#cb3a68"
  slate: "#687082"
  app-dark: "#060a16"
  surface-dark: "#0a0f1e"
  raised-dark: "#131a2f"
  sunken-dark: "#070b18"
  hover-dark: "#121930"
  active-dark: "#1c2541"
  selected-dark: "#262959"
  line-dark: "#1a2239"
  line-strong-dark: "#313b5a"
  field-line-dark: "#6f799d"
  ink-dark: "#e6e9f5"
  ink-2-dark: "#b0b8cf"
  ink-3-dark: "#919ab6"
  accent-dark: "#6266d4"
  accent-hover-dark: "#575bc8"
  accent-ink-dark: "#b1b4f8"
  accent-soft-dark: "#262959"
  on-accent-dark: "#ffffff"
  mark-dark: "#f1f2ff"
  mark-fold-dark: "#8d92ea"
  danger-dark: "#ff8d8f"
  danger-soft-dark: "#341726"
  warn-dark: "#f0bb62"
  warn-soft-dark: "#2d2318"
  ok-dark: "#6fcf97"
  ok-soft-dark: "#0e2a29"
  star-dark: "#f0b83f"
  violet-dark: "#9d95f2"
  blue-dark: "#6ba4f5"
  teal-dark: "#45bcc0"
  green-dark: "#5fc083"
  amber-dark: "#e0ab3e"
  orange-dark: "#f08a52"
  rose-dark: "#f0769b"
  slate-dark: "#a0a7b8"
typography:
  display:
    fontFamily: "'Inter Variable', ui-sans-serif, system-ui, sans-serif"
    fontSize: "1.75rem"
    fontWeight: 600
    lineHeight: 1.25
    letterSpacing: "-0.025em"
  headline:
    fontFamily: "'Inter Variable', ui-sans-serif, system-ui, sans-serif"
    fontSize: "1.375rem"
    fontWeight: 600
    lineHeight: "1.75rem"
    letterSpacing: "-0.025em"
  title:
    fontFamily: "'Inter Variable', ui-sans-serif, system-ui, sans-serif"
    fontSize: "1.0625rem"
    fontWeight: 600
    lineHeight: "1.5rem"
  section:
    fontFamily: "'Inter Variable', ui-sans-serif, system-ui, sans-serif"
    fontSize: "0.9375rem"
    fontWeight: 600
    lineHeight: "1.5rem"
  reading:
    fontFamily: "'Inter Variable', ui-sans-serif, system-ui, sans-serif"
    fontSize: "0.9375rem"
    fontWeight: 400
    lineHeight: 1.625
  body:
    fontFamily: "'Inter Variable', ui-sans-serif, system-ui, sans-serif"
    fontSize: "0.875rem"
    fontWeight: 400
    lineHeight: "1.375rem"
  label:
    fontFamily: "'Inter Variable', ui-sans-serif, system-ui, sans-serif"
    fontSize: "0.875rem"
    fontWeight: 500
    lineHeight: "1.375rem"
  meta:
    fontFamily: "'Inter Variable', ui-sans-serif, system-ui, sans-serif"
    fontSize: "0.8125rem"
    fontWeight: 400
    lineHeight: "1.25rem"
  micro:
    fontFamily: "'Inter Variable', ui-sans-serif, system-ui, sans-serif"
    fontSize: "0.75rem"
    fontWeight: 400
    lineHeight: "1.125rem"
rounded:
  sm: "4px"
  md: "6px"
  lg: "8px"
  xl: "12px"
  full: "9999px"
spacing:
  "1": "4px"
  "2": "8px"
  "3": "12px"
  "4": "16px"
  "5": "20px"
  "8": "32px"
  "10": "40px"
components:
  button-primary:
    backgroundColor: "{colors.accent}"
    textColor: "{colors.on-accent}"
    typography: "{typography.label}"
    rounded: "{rounded.md}"
    padding: "0 12px"
    height: "32px"
  button-primary-hover:
    backgroundColor: "{colors.accent-hover}"
  button-secondary:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    typography: "{typography.label}"
    rounded: "{rounded.md}"
    padding: "0 12px"
    height: "32px"
  button-secondary-hover:
    backgroundColor: "{colors.hover}"
  button-secondary-active:
    backgroundColor: "{colors.active}"
  button-ghost:
    textColor: "{colors.ink-2}"
    typography: "{typography.label}"
    rounded: "{rounded.md}"
    padding: "0 12px"
    height: "32px"
  button-ghost-hover:
    backgroundColor: "{colors.hover}"
    textColor: "{colors.ink}"
  button-danger:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.danger}"
    typography: "{typography.label}"
    rounded: "{rounded.md}"
    padding: "0 12px"
    height: "32px"
  button-danger-hover:
    backgroundColor: "{colors.danger-soft}"
  icon-button:
    textColor: "{colors.ink-2}"
    typography: "{typography.label}"
    rounded: "{rounded.md}"
    padding: "0 8px"
    height: "32px"
  icon-button-hover:
    backgroundColor: "{colors.hover}"
    textColor: "{colors.ink}"
  field:
    backgroundColor: "{colors.surface}"
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    rounded: "{rounded.md}"
    padding: "0 10px"
    height: "32px"
  field-disabled:
    backgroundColor: "{colors.sunken}"
    textColor: "{colors.ink-3}"
  sidebar-item:
    textColor: "{colors.ink-2}"
    typography: "{typography.body}"
    rounded: "{rounded.md}"
    padding: "0 8px"
    height: "30px"
  sidebar-item-current:
    backgroundColor: "{colors.active}"
    textColor: "{colors.ink}"
    typography: "{typography.label}"
  thread-row:
    textColor: "{colors.ink}"
    typography: "{typography.body}"
    padding: "10px 12px 10px 36px"
    height: "83px"
  thread-row-compact:
    padding: "6px 12px 6px 36px"
    height: "56px"
  thread-row-wide:
    padding: "0 12px 0 36px"
    height: "44px"
  thread-row-wide-compact:
    padding: "0 12px 0 36px"
    height: "36px"
  thread-row-selected:
    backgroundColor: "{colors.selected}"
  thread-row-open-while-selecting:
    backgroundColor: "{colors.active}"
  selection-bar:
    backgroundColor: "{colors.accent-soft}"
    textColor: "{colors.accent-ink}"
    padding: "12px 12px 10px"
    height: "97px"
  selection-bar-wide:
    padding: "8px 12px 7px"
    height: "48px"
  menu:
    backgroundColor: "{colors.raised}"
    textColor: "{colors.ink}"
    rounded: "{rounded.lg}"
    padding: "4px"
  menu-item-focus:
    backgroundColor: "{colors.selected}"
    rounded: "{rounded.md}"
    padding: "4px 8px"
  dialog:
    backgroundColor: "{colors.raised}"
    textColor: "{colors.ink}"
    rounded: "{rounded.xl}"
  toast:
    backgroundColor: "{colors.raised}"
    textColor: "{colors.ink}"
    rounded: "{rounded.lg}"
    padding: "6px 6px 6px 14px"
  key-cap:
    backgroundColor: "{colors.sunken}"
    textColor: "{colors.ink-2}"
    rounded: "{rounded.sm}"
    padding: "0 4px"
    height: "18px"
  category-dot:
    rounded: "{rounded.full}"
    size: "9px"
---

# Design System: Deskpost

## Overview

**Creative North Star: "The Sorting Desk"**

Picture a clear desk where the post has already been put in its place. Every pile has a label, the label says why the letter is there, and nothing on the desk asks for attention unless it needs an answer. Deskpost's interface works the same way: cool neutral greys by day and midnight blue by night, hairline rules between things, and a single violet that points to what is selected, what has focus and what to press.

The form is the familiar three-column mail app, and that is a deliberate choice. Convention does the explaining, so the effort goes into alignment, density, complete states and speed. The bar for finish is Linear and Notion.

Light and dark are two designed themes with their own values, not one theme inverted. In light, the sidebar is slightly darker than the page and floating surfaces are lifted by shadow. Dark is midnight: a near-black blue ground on which surfaces get lighter as they come forward, and floating ones gain a faint light edge.

**Key Characteristics:**

- One accent on a neutral ground, used for meaning and never for mood.
- 14px interface text on 32px controls: dense, with a small set of steady heights.
- 1px rules and spacing do the grouping.
- Flat at rest. Shadow belongs to things that float.
- Category colour always travels with the category's name.
- The common actions have a key, and the key is shown beside the name.

## Colors

Cool greys with a slight blue cast carry the light theme, and midnight blue carries the dark one; in both, one violet carries meaning. The midnight blues stay deep and low in colour, so Violet Wash is still the only fill that reads as violet. Each token below has a light value and a dark one, stored in the frontmatter as `name` and `name-dark`. In code the pair shares one name: `src/styles.css` swaps the value when `data-theme` changes, so a component written with `bg-surface` is already correct in both themes. The three text tokens are `--text`, `--text-2` and `--text-3` in CSS and `ink`, `ink-2` and `ink-3` as utilities. `accent-ink` is `--accent-text`.

### Primary

- **Deskpost Violet** (`accent`, #5b5fc7 light, #6266d4 dark): the fill of the main action, a switch that is on, a ticked checkbox (with an `accent-ink` edge, which keeps 3:1 on Violet Wash in dark), and the outline of a focused field. The brand mark has two colours of its own: `mark` (#5b5fc7 light, #f1f2ff dark) and, for the side that folds in, `mark-fold` (#a7abf0 light, #8d92ea dark).
- **Deskpost Violet, pressed darker** (`accent-hover`, #4d51b6 light, #575bc8 dark): hover on a violet fill. It goes darker in both themes so the white label stays readable.
- **Deskpost Violet Ink** (`accent-ink`, #4a4eb8 light, #b1b4f8 dark): violet as text. Inline actions such as "Load images" and "Undo", links, the tick in a menu, and the global focus ring. It is also the line under a field without a box while you type in it, and a line between the panes that is dragged or has focus.
- **Violet Wash** (`selected` and `accent-soft`, #ececfa light, #262959 dark): the background of a selected conversation, of the open one while nothing is selected, the focused menu item, the selection bar, the active Ask AI button and the sample-mailbox banner.

### Neutral

- **Desk Grey** (`app`, #f7f7f8 light, #060a16 dark): the window ground and the sidebars.
- **Paper** (`surface`, #ffffff light, #0a0f1e dark): the list, the reading pane, settings and fields.
- **Lifted Paper** (`raised`, #ffffff light, #131a2f dark): menus, dialogs, toasts, tooltips, the floating composer and the pressed half of a segmented control.
- **Tray** (`sunken`, #f3f3f5 light, #070b18 dark): segmented control tracks, key caps, address chips, quoted request text, the blocked-images notice and disabled fields.
- **Hover** (`hover`, #f0f0f3 light, #121930 dark) and **Pressed** (`active`, #e7e7ec light, #1c2541 dark): the two interaction steps. Pressed is also the resting fill of the current sidebar item, avatars, provider initials, and the open conversation while others are selected.
- **Hairline** (`line`, #e4e4e9 light, #1a2239 dark): dividers between rows, columns and sections, and the border of menus, dialogs, toasts and the HTML mail frame.
- **Firm Line** (`line-strong`, #cfcfd7 light, #313b5a dark): borders of buttons, attachments, key caps and the floating composer, toolbar dividers, and the top edge of a docked panel.
- **Field Line** (`field-line`, #8a8c98 light, #6f799d dark): the borders of boxed inputs, the list checkbox and switches that are off. It keeps at least 3:1 against `surface`, which the two lighter lines do not.
- **Ink** (`ink`, #1c1d21 light, #e6e9f5 dark): names, subjects, message text and labels.
- **Second Ink** (`ink-2`, #4b4d57 light, #b0b8cf dark): read subjects, sidebar items, toolbar icons and explanatory text in dialogs.
- **Third Ink** (`ink-3`, #63656f light, #919ab6 dark): times, previews, counts, notes and placeholders. It passes 4.5:1 on every neutral background and on Violet Wash, so it is the lightest text allowed.

### Status

- **Danger** (`danger`, #b4232c light, #ff8d8f dark): errors and destructive labels. `danger-soft` is its hover fill.
- **Warning** (`warn`, #8a5300 light, #f0bb62 dark): text that needs a second look. Notices put it on `warn-soft`, such as an AI provider's conditions that wait to be confirmed, or a forgotten attachment.
- **Good** (`ok`, #1a7346 light, #6fcf97 dark): a passed connection check, a ready key, an enforced privacy control. `ok-soft` is defined and not yet used.
- **Favourite** (`star`, #b47700 light, #f0b83f dark): the filled star, and nothing else.

### Category dots

Eight colours a user can give a category: **violet**, **blue**, **teal**, **green**, **amber**, **orange**, **rose** and **slate**. They appear only as dots. Each keeps at least 3:1 against the sidebar, the list and a selected row in both themes. The one near miss is amber on the current sidebar item in light (2.98:1), where the name beside it does the work. The category violet (#6a5fd0) is a separate token from Deskpost Violet; do not swap one for the other.

### Named Rules

**The One Violet Rule.** Violet means selected, focused, or press this. If a new violet element is none of those, it is the wrong colour. Two things sit outside the rule: the brand mark, and the banner that marks the sample mailbox on the dev server. The current sidebar item is neutral on purpose, so the New message button above it stays the loudest thing in the column.

**The Named Dot Rule.** A category dot never appears without the category's name in the same row, menu item or accessible label. Test: read the screen in greyscale, and every category must still be clear. The colour picker in the category dialog is the exception: its dots are swatches, named by colour in their tooltip and label.

**The Token Rule.** Components use the semantic names and never raw values. There are three exceptions: the white page behind HTML mail, which senders design for; the 35% black behind a dialog and behind the sidebar when it opens over the mail; and the arrow in select fields (#808390 in both themes), because an image in CSS cannot read a token.

## Typography

**Interface Font:** Inter Variable, self-hosted (with ui-sans-serif, system-ui, sans-serif)

One family does everything, except the command or settings block that connects an agent, which is in the system's monospaced font at 13px. Inter is neutral at small sizes and holds up in long messages, so hierarchy comes from weight and ink before it comes from size. Seven sizes cover the app, from 12px to 28px, and only two of them are larger than 17px.

### Hierarchy

- **Display** (600, 28px, 1.25, -0.025em): the first-run headline. Used once.
- **Headline** (600, 22px on 28px, -0.025em): the open message's subject and the settings page title. One per screen.
- **Title** (600, 17px on 24px): the list title, dialog titles and the add-account steps. The titles of the list, Drafts and Outbox also take -0.025em.
- **Section** (600, 15px on 24px): settings section headings.
- **Reading** (400, 15px, 1.625): plain-text messages, the composer and AI answers. AI answers are held to 72ch. A message sits in a 72ch box that includes its side padding, so its lines are shorter.
- **Body** (400, 14px on 22px): the default for everything else. Notes and form help in settings are this size, mostly in third ink, and all held to 56ch. A `ch` is the width of a 0, which is wider than most letters, so that is a line of fewer than 80 characters.
- **Label** (500, 14px on 22px): buttons, field labels, setting names and the current sidebar item.
- **Meta** (400, 13px on 20px): times, list previews (in a wide list they are Body, like the subject beside them), counts, sidebar group headings (500), field errors, and small notes in the AI panel and composer.
- **Micro** (400, 12px): key caps and the size line on a received attachment. Nothing the user must read to act is this small.

### Named Rules

**The Weight First Rule.** State changes weight and ink, never size. An unread conversation is a 600 sender, a 500 subject and a time in full ink; once read, the same line drops to 400 and the row does not move.

**The Steady Digits Rule.** Times in lists and messages, sidebar and thread counts, and the position in the toolbar use tabular figures (the `time` element or the `tabular` class), so numbers do not shift as they change. Give any new count or time the same treatment.

## Layout

The window opens at 1320 by 820 and never goes below 1320 by 768. Even the widest columns fit in that. It fills the viewport and the page itself never scrolls; each pane scrolls on its own. A person chooses where the reading pane is and whether the sidebar shows. The standard is three columns:

| Column | From 1024px | Below 1024px | Can be set to |
| --- | --- | --- | --- |
| Sidebar | 232px | 200px | 200 to 320px |
| Conversation list | 380px | 288px | 280 to 560px |
| Reading pane | the rest | the rest | at least 400px |

The first two columns can be resized, and the sizes are kept with the other settings. When zooming in leaves too little room for them, the list gives way first and then the sidebar; the chosen widths return with the space. `src/lib/panes.ts` holds the numbers. Anything that lines up with a pane reads `--sidebar-width`, `--list-width` or `--list-height`, never a fixed number.

**The reading pane** is in one of three places. What is chosen stays chosen while the window has no room for it, and comes back with the space.

- **On the right:** the columns above.
- **Below the list:** the list is above, and both have the whole width beside the sidebar. The list has 40% of the height, and can be set from 200px up to what leaves the reading pane 360px. With less than 560px for the two, they take turns.
- **Hidden:** the list and the open conversation take turns in one place. The conversation has a row above its toolbar with Back to list on the left and View on the right. Back to list or Escape brings the list back where it was, with the focus on the row of the conversation. While selecting, the list keeps the place: a click or Enter selects a row instead of opening it, J and K only move as well, and a message or reply that was open waits until the selection ends.

Changing it loads nothing again. The open conversation, a reply with its text, the selection and the place in the list stay, and the focus moves only when what had it goes. So the list and the reading pane keep their place in the template.

**The sidebar** can be hidden. It is then behind a Mailboxes button and opens over the mail at 232px. The button comes first in the header of the list, of Drafts and of Outbox, and in the row of Back to list. Settings keeps its list of sections, at the width of the sidebar.

**Wide list.** From 680px a conversation, the header of the list and the selection bar are one line each. The width decides, not the chosen layout, so this is any list with the reading pane below or hidden, unless the window is narrower. The sender has 22% of the width, between 150 and 240px. The search field and the first action of the selection bar start where the subjects do, unless the title is longer.

**macOS** has its window buttons over the top left corner. Whatever is there leaves 38px free above its content: the sidebar, or without it the header of the list or the selection bar, that of Drafts and Outbox, or the row of Back to list. The window can be dragged by all of them.

Settings shares the width of the sidebar and centres its content in a 768px column with 40px side padding. Drafts and Outbox take the full width beside the sidebar.

**Fewer pixels.** Zooming in (Ctrl or ⌘ with + or −) leaves less room than the window's minimum size. Below 880px the sidebar moves behind the Mailboxes button, and a list beside the reading pane stays at 280px. Neither can be resized there. Below 680px the list and the open conversation take turns, wherever the reading pane was chosen to be, and Settings names its sections by icon. A reply takes the whole reading pane when the window is at most 480px high or, with the reading pane below the list, when that pane is lower than 480px. At the standard height that is so in a window under 800px.

**Shared edges.** The sidebar has a 12px gutter. List rows of every height leave 36px on the left for the dot or checkbox and 12px on the right. The reading pane has 32px sides, and plain message text, attachments and the reply row all start at 76px, in line with the sender's name beside the 32px avatar. HTML mail needs the width, so its frame and the blocked-images notice sit 16px from the edges. The docked composer has 20px sides.

**Rhythm.** Spacing sits on a 4px base with 2px half steps for tight pairs. Icon to label is 6px in buttons, 8px in a field or the New message button, and 10px in sidebar and menu items. Dialogs pad 20px, settings sections start 36px apart, and a setting row is at least 52px tall.

**Heights.** Buttons, icon buttons and fields are 32px. Inline action buttons and settings segments are 28px, and the All and Unread segments above the list are 24px. The account switcher, Back to mail and the first-run buttons are 36px. The toolbar is 48px, a panel header 44px, the composer footer 52px, a sidebar item 30px. List rows are fixed at 83px, or 56px in compact density, and in a wide list at 44px or 36px, because the list is virtualised: content must fit the row, not stretch it.

**The Labels First Rule.** When the reading pane narrows, words go before buttons. The toolbar hides the Category label and the position counter at 760px, all labels at 600px, and only below 540px moves the less common actions, Favourite among them, into More and drops the dividers. Ask AI keeps its label at every width, because its icon does not explain itself. These are inner widths of the toolbar, 24px less than the pane. Every action stays reachable at every width. The selection bar has its own widths, measured inside its padding: no labels below 340px, the first action from there, and from 530px also Delete, Snooze and Category. In one line with the count, which starts at 656px, Category has its label only from 690px. The seven buttons need 233px, and the narrowest list has 255px.

## Elevation & Depth

Flat at rest, with depth shown by tone. Two grounds sit side by side, Desk Grey and Paper, with a 1px hairline between them. Tray is an inset tone within a surface and normally has no border. Shadow appears only when something leaves the page and floats over other content.

### Shadow Vocabulary

- **Pop, light** (`box-shadow: 0 8px 28px rgb(20 21 30 / 0.14), 0 2px 6px rgb(20 21 30 / 0.07)`): menus, dialogs, toasts, tooltips, address suggestions, the floating composer, and the sidebar when it opens over the mail.
- **Pop, dark** (`box-shadow: 0 12px 36px rgb(2 4 14 / 0.6), 0 0 0 1px rgb(190 200 255 / 0.07)`): the same surfaces. The second layer is a light edge, because shadow alone disappears on a dark ground.
- **Segment** (`box-shadow: 0 1px 2px rgb(0 0 0 / 0.05)`): the pressed half of a segmented control. This is the only shadow on something that does not float.

### Named Rules

**The Flat Until It Floats Rule.** If a surface does not cover other content, it has no shadow. A docked reply is part of the page and gets a firm top line; the same composer opened as a window floats and gets the pop shadow.

Layers, from back to front: the lines between the panes (10), address suggestions (20, inside the composer), the floating composer (30), the sidebar over the mail (40), menus (50), toasts and tooltips (60). Dialogs use the browser's top layer. The sidebar over the mail does not, because the top layer would hide its account menu.

### Motion

Motion shows where something came from, then gets out of the way. Menus, and the sidebar when it opens over the mail, drop in over 140ms; dialogs, toasts, the AI panel and the floating composer rise over 200ms. Both use `cubic-bezier(0.16, 1, 0.3, 1)`. Buttons, fields, switches, mailbox items and list rows change colour over 150ms, and the arrow on an opened settings row turns in the same time. Menu items, segments and small text buttons change at once. Loading and syncing icons turn once a second. Surfaces do not animate on the way out. With reduced motion set in the system, entrances and transitions become instant and the turning icons stand still. A transition then takes 0s and not almost nothing, or every size would change a frame late, also those the code measures.

## Shapes

Corners are gently rounded and grow with the size of the object.

- **4px:** things inside a control. Segments, key caps, the list checkbox, the remove button in a chip, and bare text buttons such as Edit. Also the progress bar.
- **6px:** the standard control. Buttons, fields, menu items, sidebar items, chips, notices.
- **8px:** small floating surfaces and the HTML mail frame. Menus, toasts, suggestions.
- **12px:** large floating surfaces. Dialogs and the floating composer.
- **Full:** category dots, sender avatars, switches, the step numbers when connecting an account or adding an agent, and the ground of the mark on the Mailboxes button, and nothing else.

Columns, list rows and the toolbar are square and run edge to edge. All borders are 1px, except the empty dot for unsorted mail, which is a 1.5px ring.

Icons are Lucide outlines at 16px by default, 14px for small inline ones and 12px inside chips, checkboxes and the mark on the Mailboxes button. The stroke is 1.75 for icon buttons, menu items and most icons that stand alone. Icons placed inside a standard button, and small ticks and arrows, keep Lucide's default of 2. The tick and the minus in the list checkbox use 3 and that mark 2.5, because they are only 12px. The only filled icon is the favourite star. The brand mark is a separate drawing; its rules are in `brand/README.md`.

## Components

### Buttons

Plain, compact and predictable: 32px tall with 6px corners, 12px sides, a 14px label at weight 500 and an optional 16px icon in front. The first screen of first run uses the same buttons at 36px.

- **Primary:** Deskpost Violet fill with white text. Hover darkens it. At most one in any group of buttons.
- **Secondary:** Paper with a firm line and full ink. Hover and press step through `hover` and `active`. This is the default.
- **Ghost:** no fill or border, second ink. For the quieter choice beside another button.
- **Danger:** looks like a secondary button with a red label. The border turns red and the fill turns `danger-soft` on hover. It is never solid red; the dialog's words carry the warning.
- **Inline action:** a smaller button for notices, toasts and Clear in the selection bar, such as "Load images". 28px tall, 6px corners, 8px sides, violet ink at weight 500, and a `hover` fill.
- **Loading:** a spinning icon joins the label and the button stops taking input. Where the wait is long, the label also says what is happening ("Checking the connection").
- **Disabled:** 55% opacity, no pointer events.
- **Focus:** a 2px `accent-ink` outline, 1px away. This is the default for everything focusable. Fields, list rows and menu items adjust it as noted below. The borderless inputs in the composer and command palette show the caret, and the ruled line under them turns `accent-ink`.
- **High contrast:** in the system's forced colours mode, a primary button gets an edge, as its fill is gone. Backgrounds that carry state (selected row, current item, pressed segment, switch) are redrawn in `Highlight`. The open row while others are selected has a `Highlight` bar at its left edge instead, and a row that a menu is open for has a dashed edge, so that the three differ. The line that resizes a pane is 4px of `Highlight` under the pointer and with the focus. Give any new state the same, in `src/styles.css`.

### Icon buttons and the action toolbar

The toolbar is the signature of the reading pane: 48px tall, always present while a message is open, and grouped by purpose with short vertical dividers. The order is respond, then clear away, then mark, then Ask AI, then previous and next. While others are selected, it keeps only what is for the open conversation (reply, forward, Ask AI, unsubscribe, previous and next); the rest is in the selection bar, so each action is on screen once.

- **Shape:** 32px tall and at least 32px wide, 6px corners, 16px icon. The common actions also carry a word.
- **Touch:** where the pointer is a finger, as in the sample mailbox on a phone, the buttons of the narrow toolbar are 40px. Previous and next then move into More.
- **States:** second ink at rest; hover adds a fill and full ink; an open menu holds the `active` fill. Ask AI turns Violet Wash while its panel is open. Disabled is 40% opacity.
- **Names:** a button tied to a command takes its key, and by default its name and tooltip, from `src/lib/commands.ts`, the same list that feeds the command palette and the shortcut sheet. Toggles change the name to match their state ("Mark as read"), in the palette too. Move to Inbox, Delete for good and Bring back now depend on where the mail is. They are commands like the others, but have no key.
- **What is offered:** only what changes something for the mail it is for, or for at least one of the selected. So mail in Sent alone has no Archive, Mark as junk or Snooze, and only mail in the inbox can be snoozed. What can be archived shows Archive, other mail that can go back shows Move to Inbox. In Archive it is always Move to Inbox, and Trash and Junk have Move to Inbox and Delete for good. One exception: Mark as unread is also there for mail that is only the user's own, where it says "Nothing changed".

### Selection bar

While at least one conversation is selected, this takes the place of the list header (title, All and Unread, View, search). It is as tall as that header, 97px, or 48px in a wide list, so no row moves when the first is selected or the last let go. Violet Wash, 12px sides.

- **First row:** a checkbox in line with those of the rows, the count in line with the senders, and Clear in line with the times. The checkbox is mixed while some rows are selected and ticked when all are. It selects all that is loaded, or nothing. In a wide list both rows are one line: the count, Clear, then the actions, with 4px between Clear and the first of them.
- **Second row:** Archive, Delete, Mark as junk, Snooze, a divider, Favourite, Mark as read, Change category. The mail decides which of them are there, as in the toolbar. When zoomed so far in that they do not fit, they scroll sideways.
- **Keyboard:** the actions are one tab stop, the one used last or else the first there is, with Left, Right, Home and End inside. H and L open the menus here, R, A, F and I stay with the open message. Search gives the selection up.
- **Read out:** the count is announced as it changes, and so is the end of the selection.
- **List not loaded:** the count stays, the actions are disabled and Clear works.
- **Focus:** when the control with the focus goes, the focus goes to the row that took the place of the first one that left, else to the row last selected, else to the reading pane or the list. Focus in the message or a reply stays there.

### Tooltips and key caps

One tooltip serves the main window: 28px tall, 6px corners, 13px text at weight 500, with the key beside the name. It waits 450ms, then appears at once on neighbours while the user moves along a row. It is drawn below dialogs, so nothing inside a dialog should depend on it. Key caps are 18px tall on Tray with a firm line.

### Inputs

- **Style:** 32px tall, Paper, a 1px field line, 6px corners, 10px sides. Text areas share the look at a set number of rows.
- **Hover:** the border steps up to third ink, which raises its contrast in both themes.
- **Focus:** a 2px Deskpost Violet outline takes the place of the border, so nothing moves.
- **Error:** a `danger` border, with the reason in words underneath.
- **Disabled:** Tray fill and third ink.
- **Labels:** a form field has a visible label above it, weight 500, and its placeholder is only an example or a hint. Fields grouped on one line (server settings, the rule builder), search and one-line prompts carry an accessible name instead. A control in a settings row is labelled by the row. In the composer, To, Cc and Subject sit on ruled lines with no box.

### Switches and segmented controls

- **Switch:** 36 by 20px. Off is a field line with a grey knob on `active`; on is solid Deskpost Violet with a white knob. The knob slides for 150ms.
- **Segmented control:** two or three choices on a Tray track with 2px padding. The chosen one is lifted paper with full ink. It is neutral, because it shows a setting and not a selection to act on.

### Progress bar

6px tall and at most 384px wide: third ink on `active`, below the words that say what goes on. It is neutral, because it shows how far something is and nothing to press. In forced colours it gets an edge, and its fill is the colour of the text.

### Sidebar

Desk Grey with 30px items: a 16px icon or a category dot, the name, and a count in third ink. Hover uses `hover`. The current item uses `active`, full ink and weight 500. Group headings are 13px at weight 500 in third ink, in sentence case. The New message button sits under the account switcher and is the only violet control in the column.

**An update** gets one line at the foot, above the time of the last check, only while there is something to do about it: it is ready, it can be downloaded, or the restart waits for a message. 13px, the words in second ink and one text button in full ink, underlined and at weight 500. It is not violet, because New message is. The button goes below the words when the column is narrow. Nothing opens and the focus does not move. Changes are read out from one place in the window, also in Settings and while the sidebar is closed. A check by hand is read out in full, but not each step of a download. An automatic one is silent until it has found something, as it comes every 6 hours. So is an install that failed in an earlier run, as it is found at each start.

**What agents did** may get a second line of the same form, after the update line when both are due: one total of what agents read and changed since the list was last opened ("Claude Code read 14 and changed 12 conversations"), counted up in place, with "Review" as its text button. It has no dismiss and goes when the list has been opened. It is read out once, when it appears. While every agent waits for a review, the line starts with "Agents are stopped until you review what they did", also when there is no total, and that is read out when it begins. While agent access is on, the words "Agents allowed" follow the time of the last check ("Checked 2 min ago. Agents allowed") and go on to the next line where the column is narrow, in third ink and without a dot: an agent that is attached is no good news to show in green, and nothing here pulses, counts or raises a toast.

**The Mailboxes button** stands in for the sidebar when that is not beside the mail. While something waits at the foot of the sidebar it carries a mark, a 12px exclamation mark in a circle, in the colour of the icon, at the top right on a round of Paper. Its name, and so its tooltip, then says what: "Mailboxes, sync problem", and in the same way "update ready", "update available", "restart waiting", "what agents did" or "agents stopped". It gives no count, as that goes up while an agent works.

**A restart for an update** first waits for a message that is on its way. Then nothing takes input while the open message is saved and the update installed, not even an open dialog or menu, so any new layer has to follow `blocked` in the ui store. The window looks as before, and a toast with Undo stays where it is. If the restart ends, the focus is back where it was, and a toast says why unless the user ended it. After an update, one toast says so and offers the release notes. After one that could not be installed when the user quit, one toast says that, as an error, and leads to About. It waits until the question about automatic checks is answered, and until there is a first account.

### Lines between the panes

The hairline to the right of the sidebar and of the list is also the handle that resizes it. With the reading pane below, it is the one under the list, and moves up and down. It looks like any other hairline until it is used. The area that takes the pointer is 8px wide, centred on the line.

- **Hover:** a 2px `field-line`, after 100ms, so it does not flash when the pointer only passes over it.
- **Dragging and keyboard focus:** a 2px `accent-ink` line.
- **Pointer:** the panes follow the drag. Escape puts the size back, and a double click returns to the standard size.
- **Keyboard:** Left and Right move it 16px, or 64px with Shift. Up and Down do it for the line under the list. Home and End go to the limits. The size is saved once, when the key or the pointer is let go.
- **Without dragging:** General settings offers Narrow, Standard and Wide for the sidebar (200, 232 and 288px) and the list (280, 380 and 480px), and Short, Standard and Tall for the height of the list (200px, 40%, and 640px or as much as fits). A row is there only while the chosen layout uses that size.
- **Read out:** as a vertical or horizontal line, with its size in pixels.

### View menu

A button with only an icon, named View: beside All and Unread in the header of the list, and at the right of the row of Back to list. Like the rest of the header it gives way to the selection bar. The menu is 304px wide, in line with the right edge of its button. The group "Reading pane" has "On the right", "Below the list" and "Hidden", and under a hairline "Show sidebar" is ticked or not.

- **The tick** is at what was chosen, not at what the window falls back to. A choice without room says "Needs a larger window" in third ink. With wider letters that takes a second line, and the name of the choice is never cut. It is not dimmed, as it can still be made.
- **After a choice** the menu closes and the focus is on View, also where the button has moved.
- **Elsewhere:** General settings has the rows "Reading pane" and "Sidebar", with the same note under the row when what is chosen has no room. The command palette has "Reading pane on the right", "Reading pane below the list", "Hide the reading pane" and "Show or hide the sidebar", without keys. It leaves out the place that is already chosen.

### Conversation row

Three lines in a fixed 83px: sender and time, subject, then preview and category name. Compact density drops the preview and moves the category name up to the subject line, for a 56px row.

In a wide list it is one line of 44px: sender and count, subject and then preview in third ink, category name, attachment, favourite, time. Compact density leaves out the preview, for 36px. Every part keeps its place when a row has none of it, so the columns line up. When rows change their height, the first one in view stays the first, unless the row with the focus, or else the open one, would leave the view. The list then scrolls just far enough to keep that one, as it does when it gets lower itself.

- **Keyboard:** Tab reaches one row, and then its checkbox: the row that last had the focus, or the one opened since. Up and Down open the row above or below, and the focus goes with the open conversation. While selecting they only move the focus, and so do Ctrl or ⌘ with Up and Down at any time, so that nothing is marked as read on the way. J and K open the next and previous one, as the buttons do. Where the list and the conversation take turns, J, K, Up and Down only move the focus in the list, and Enter opens. In the conversation J and K go to the next and previous one.
- **Selecting:** the checkbox is drawn at 18px and pressed at 24px. X selects the row with the focus, or the open conversation when the focus is not in the list. While selecting, Space does the same for a row, and a click or Enter opens it, or selects it too where the two take turns. Actions are never for a row that only has the focus.
- **Several at once:** Shift with a click selects everything from the row last selected or let go to this one. Without one, it starts at the open row, or else at the row with the focus. Shift with Up or Down selects the row and the next one. Both only add, and open nothing. ⌘A or Ctrl+A selects all that is loaded, when the focus is on a row or in the selection bar; elsewhere the key is left to the system.
- **Dot to checkbox:** a checkbox takes the place of the category dot when the pointer is over the row, when the checkbox itself has keyboard focus, and in every row while selecting. The text does not shift.
- **Selection:** it stays while its mail stays in the list, so several actions can follow each other, such as Mark as read and then Archive. A row that leaves the list leaves the selection, and Undo selects it again. An action that changes nothing leaves the rows, the selection and the open conversation as they are, and a toast says "Nothing changed".
- **Read out:** when another conversation comes up in the place of the list, such as after J or Archive, its people and subject are read out, as there is no row for the focus to go to. After a toast they wait 2 seconds, so that it is heard first.
- **Unread:** weight, as in the Weight First Rule. There is no extra badge, because the dot already means category.
- **Open:** Violet Wash across the full width of the row. While others are selected it is the neutral `active` fill, so that violet means selected and nothing else.
- **Selected:** Violet Wash and a ticked checkbox.
- **Focus:** the ring is drawn 2px inside the row so its neighbours do not hide it.
- **Menu:** a right click, the Menu key or Shift+F10 opens a menu for the row, without opening the conversation, marking it as read or selecting it. On a Mac, Ctrl-click does the same and Cmd-click selects; elsewhere Ctrl-click selects. While the menu is open, every row it is for has a 2px `ink-3` outline, drawn 2px inside. It is neutral, because violet means selected.

### Reason line

The line under every subject: the category dot, then a plain sentence such as "In **Clients** because you have written to this sender 14 times". The category name is a button that opens the category menu. If mail is unsorted, the dot is an empty ring and the line offers "Choose a category". This is how the interface shows its reasoning, so it is never hidden behind a tooltip.

### Message

A hairline divides the messages of a conversation. Unread ones and the last are open; the others show one line of preview. The whole header opens and closes a message, unless it is the only one: it takes the `hover` fill under the pointer, and a chevron at its right end, in third ink, turns when the message is open. What has a use of its own in an open header (the address and the unfolded addresses, which can be selected, the line "to ..." and Reply) lies above that button, and the fill goes while the pointer is on it. The sender is at weight 600 and takes at most two thirds of the line, so that a long name always leaves room for the address. The address and the time are in third ink. Reply stands before the time, so that the time and the chevron stay where they are when the message opens. The line "to ..." unfolds all addresses in a row of their own, across the width of the text. Attachments are 44px buttons with a firm line. Under the last message is the reply row: a button that looks like a field and says who the reply goes to, Reply all when there is more than one recipient, and Forward.

### Draft with AI

A new message has "Draft with AI" in its footer, with its label, as the icon does not explain itself. The panel opens in the place of the footer, so there is never a second Send beside the one that sends the request. It has at most 62% of the composer, and while the request is on screen as much as that needs, whatever the layout of the panes. The rest of Request review holds here too. In it Ctrl or ⌘ with Enter asks for the draft and Escape closes the panel, and neither reaches the message. "Add to the message" puts the draft above what is written, and replaces nothing.

### A draft an agent wrote

The composer shows a bar above its footer, outside the part that scrolls: "Written by Claude Code. Check who it goes to and what it says before you send." It is ordinary text in second ink over a hairline, with no warning colour, for the reason given under Request review. In the drafts list "By Claude Code" stands in third ink before the subject, and gives way to the subject in a narrow window. Both stay until the message is sent or the draft deleted, also after the agent is removed.

### Menus

Lifted paper with 8px corners, 4px padding and the pop shadow. Items are at least 32px tall. Hover and keyboard focus both use Violet Wash, and the focus ring is drawn 2px inside the item. The current choice has a violet tick. A menu opens 6px from its button and flips above when there is no room. A menu with a form (under it for Category, beside it for Snooze and Send later) is a small dialog: arrows move between the choices and Tab reaches the form. A menu acts on what it was opened for, even if part of that leaves the list, and closes when all of it has. On a menu, a right click does nothing.

**Choosing a time** (Snooze and Send later) is a menu of 540px: the quick choices at the left, as wide as in a menu of their own, with the note at their foot, then a hairline and a month at the right. In a window with no room for that it is 272px wide and the month goes under the choices. No part of it is the system's own date field.

- **The month:** always six weeks, so the menu keeps its size. Days are 32px tall with 6px corners. The chosen day is solid Deskpost Violet, today is at weight 600 with a short line under it, days of the months around it are third ink, and past days are dimmed and cannot be chosen. The week starts on the day it does in the user's region.
- **The time:** a field to type in, which takes "9", "9:30", "3 pm" or "15:00". Up and Down go to the next quarter of an hour. Until the user sets it, it is nine in the morning, or the next full hour on a day when that is over. Under it, one line says in full what the button will pick, or in `danger` why it cannot.
- **Keyboard:** all days are one tab stop. The arrows choose as they move, Home and End go to the ends of the week, Page Up and Page Down to another month, with Shift to another year. It opens at tomorrow.

**The row menu** opens at the pointer, or under the row when a key opened it. Where there is no room to the right or below, it opens to the left or above, and it always stays 8px inside the window. Scrolling, resizing or a click elsewhere closes it, and the focus goes back to the row.

- **What it is for:** the row alone, or everything selected when the row is part of a selection. When that needs saying, the first line says it in third ink: "3 conversations", or "This conversation only" for a row outside the selection, which then stays as it is. That line is also the menu's name, and the arrows skip it.
- **Order:** Reply, Reply all, Forward; then what clears the row away; then what marks it; then Select or Clear selection. The names, the keys and what is offered are those of the toolbar. What does not apply is left out, not dimmed. Replying is only for one conversation, and not while selecting where the list and the conversation take turns.
- **Snooze and Change category** close it and open their own menus at the same point, for the same conversations.

### Dialogs

Lifted paper with 12px corners over a 35% black backdrop, 448px wide unless the content needs more.

- **Confirmation:** the title asks the question ("Remove this account?"), the text says what will happen and what will not, and the buttons sit at the bottom right with the safe choice first. Labels name the result ("Keep account", "Remove account"); where nothing is destroyed, the safe choice is "Cancel", or "Keep it off" when the dialog asks to turn something on. What it asks about is fixed when it opens. If some of it no longer applies, the count follows; if none does, the dialog closes and a toast says why.
- **While it works:** a dialog whose work cannot be stopped stays until that is over. The button that was pressed spins, the others and Close are dimmed, and Escape and a click beside it do nothing. When the work fails, the dialog is still there with what was typed, a toast says why, and the focus is back on the button. Only the dialog's own work holds it, never a reload or a sort that runs behind it.
- **Unsubscribe:** names the sender of the message that is unsubscribed. It waits for someone else's server, which can take half a minute, so it is the exception: it can be closed meanwhile. "Cancel" becomes "Close" once the request has gone out, as closing no longer stops it. The answer comes as a toast, and closes the dialog if it still asks about that message. A request that still runs is not sent again.
- **Erase everything:** a confirmation with one more step. The danger button works only after the person types ERASE. If something could not be deleted, a second dialog says what is left, with Continue as its only button.
- **Open question:** whether to check for updates automatically, at the first start that already has an account. Neither answer is the suggested one, so both buttons are secondary. Closing it counts as the first, "Only when I ask". It is the only dialog that opens by itself.
- **Consent for an agent:** a confirmation, asked for each agent and each account when the agent gets its first level there ("Let Claude Code read mail in work@example.com?"), and once for the switch that lets agents connect. "Keep it off" comes first. It opens only from the person's own choice in Settings, and a change between levels afterwards asks nothing.
- **Form:** a plain title ("New rule"), with Cancel and the primary button at the bottom right. Delete, if there is one, sits alone at the bottom left.
- **Reading:** for long text, such as the licences in About. 640px wide, with Close at the top right and no buttons at the bottom. Only the text scrolls, under a hairline. Tab reaches it, and its focus ring is drawn inside. The licences of other software are a list with a search field and a count above it. An entry opens in the same dialog, with "Back to the list" above it. Going back returns to the same place in the list, and the focus to the same entry.

### Command palette

A 576px dialog with no visible title. A 48px search row with 15px text and no box sits on a hairline, above results in 36px rows with 6px corners and 13px group names in third ink. One Violet Wash highlight follows both the pointer and the arrow keys, and each command that has a key shows it on the right.

What can be done with the open or the selected conversations has the name it has in the toolbar, so an unread one shows "Mark as read". "Mark as unread" finds it as well.

### Toasts

A toast waits while the pointer or focus is on it, except Sending, which ends when the message leaves. One stays until it is closed: after an update that failed, where the old Deskpost is and that it has to be moved back before quitting. Of the others, the oldest goes when a fourth comes. Z takes back the newest of these offers. Clicking a button on a toast leaves the focus where it was; after a key, the focus goes back to the open conversation or its pane.

At the left, over the list and at most 356px wide, so they stay clear of the reply and AI buttons in the reading pane.

- **Beside the reading pane:** 16px from the bottom of the window.
- **Above the reading pane:** 16px above the line under the list.
- **Over a conversation in the place of the list:** 16px from the bottom, or as much higher as it takes to stay 8px clear of the toolbar, the reply buttons, Send and the buttons of the AI panel. With no such place, the toolbar, the reply buttons and Send come first.
- **While the floating composer is open:** 80px from the bottom, above its Send button. Where the reading pane is below or hidden, they stay clear of the buttons of the conversation too.
- **While the sidebar is open over the mail:** 128px from the bottom, above its foot, so that Undo and "Do not restart" can both be reached. Above the reading pane they are higher than that already.

Lifted paper with 8px corners and the pop shadow, an optional action in violet ink, and a dismiss button. Errors add a red icon and use the same neutral surface.

### Connecting an account

One column, at most three pages, the same on first run and in Settings. Each page has one heading and Back, except that the first page of first run has no Back. The address and password pages have one primary action; on the provider page, choosing a row goes on. Pages change at once.

- **Address:** one field, Continue and, as a ghost, Choose a provider. On first run the logo and the headline stand above it and three facts below it. An Outlook.com, Hotmail, Live or MSN address goes no further than this page, which says why.
- **Provider:** only when the address does not tell it, or when asked for. After an address that did not tell it, a line above the list says: "Companies often use Google. Mailboxes at Microsoft 365 cannot be connected. If you are not sure, ask whoever set up your email." Rows of 48px with the initial, the name and, in third ink, what it takes to connect. No logos here.
- **Password:** the heading names the provider, with the address and Change under it. What the person does is numbered: 22px round figures on `active`, the text beside them. The first step says how to get the password and, where the provider has a page for it, opens that page. The second takes the password.
- **Focus:** it goes to the first field or button of each page, and a screen reader reads the heading with it. After a refusal it is in the password field, with the reason under it and everything typed still there.
- **Not possible:** say so, say why, and offer the way on. Server settings stay closed until they are asked for. They are open from the start for Proton, because Bridge shows its own username and ports, and for a provider that is not in the list, where they are part of the first step.

### Settings lists

Sections are a heading, a short note and rows divided by hairlines. A note says what someone needs to decide at that place, in about 25 words, and says it once on the page. It may be longer only where honesty needs it: what is sent where, that recognition can miss some, and what a list leaves out or keeps. The conditions of a consent stand in its dialog, in full.

Details that few people need fold in place, behind a line of weight 500 in second ink that names them, with a chevron after it (`Fold.vue`): "Privacy details" of a provider, and "About this list" under "What agents did". "What no agent can do" is open while agent access is off, when it helps to decide, and closed once it is on. What must not be missed never folds: that mail an agent reads goes to its company, how long a provider may keep mail, and that recognition can miss some.

A section can have one button to the right of its heading, such as "Clear list". A row has its name and note on the left and, on the right, one control or a plain value in second ink. A rule is different: its switch comes first, and its category and Delete are on the right. Accounts, AI providers, agents, and the requests listed under Privacy and data and under "What agents did" open in place, below their own row. A row of such a list may carry one ghost button beside the control that opens it, as Undo does in "What agents did": a sibling of that control, never inside it, in second ink and not violet, since a page of them would be a page of violet. Its name says what it acts on ("Undo: archived 12 conversations"), and when it can no longer run, words take its place.

Adding an agent opens in place between two hairlines, with the numbered steps of Connecting an account; the heading of a step that is not reached yet is in third ink. The command or settings block stands on Tray with 6px corners, with Copy below it. Other text that is quoted exactly, such as a request, a path or a link, has the same ground and size, in Inter.

About starts with the logo and the version. The section Updates comes next, so that it is in view when a check opens the page: what is known in a few sentences, and up to two buttons under them. If Deskpost was replaced on the disk while it runs, the sentences say to quit it and open it again. There is no button then, and no line in the sidebar, as a download would not help. The switch for automatic checks is a row below. When a button goes because it was pressed, the focus stays with the sentences. A store that updates Deskpost is named there, without a button or a switch. A few lines in second ink and three rows follow, each with a secondary button: Deskpost's licence, the source code, and the licences of other software. A row that opens the browser says so in its note.

### Empty, loading and failed states

In the mail columns, empty and failed areas show a centred line at weight 500, one sentence in third ink, and usually a secondary button 16px below that offers the next step. Loading areas show still grey bars in `active` and `hover` with 4px corners, shaped like the content to come.

An empty list in a settings section is one line in third ink between two hairlines, on the left; only an empty Accounts list is centred. In a dialog or the AI panel, loading is said in words, on the left ("Loading the list").

If the mail cannot be opened, one screen fills the window. Its text is longer, so it is a left-aligned column of at most 448px in the middle: a title, what happened in second ink, the path of a damaged file on Tray, and the buttons. "Start over" stands next to "Try again" only when the key is missing or the file is damaged, and asks first. Under a hairline is the same status of updates as in About. "Try again" is the primary button, unless the mail is from a newer version: then only an update helps, and its button is the primary one. Opening itself shows nothing for the first second, and then "Opening your mail".

### Request review

The panel shown before every AI request the user starts. (Automatic AI sorting, which is off by default, asks once per account in a dialog and lists its requests under Privacy and data instead. An agent the person added sends no request of Deskpost's, so nothing is reviewed before it reads: what it searched for, read and changed is listed afterwards under Settings, Agents.) It rises from the bottom of the reading pane under a firm line, to at most 62% of its height. Unless the pane is beside the list, a request may take all of it below the toolbar, so that what is removed, the cost and how long it is kept show without scrolling where they fit. In a window narrower than 680px its sides are 16px. It lists, as a ruled table, where the request goes, the model, what it contains, what was removed, the estimated cost and what the provider keeps. The full text is one click away, from a button beside Send, and opens above that bar. A reminder that the request may contain other people's information stands directly above the Send button, in the bar that stays in view. It is ordinary text, because an alarm shown every time is soon ignored. It uses the same type, rules and buttons as the rest of the app.

The answer takes the place of the request. Under it are at most one primary button that uses it, such as "Edit as a reply" or "Move to Clients", then Copy for text, and a ghost button to ask again. Nothing is used before that is pressed. A 13px line in third ink always follows: "AI can be wrong. Check it before you rely on it.", with a link to report the answer.

## Do's and Don'ts

### Do:

- **Do** check every new screen in both themes. Each token has a light and a dark value, and both are designed.
- **Do** use the semantic utilities (`bg-surface`, `text-ink-2`, `border-line`) for every colour.
- **Do** pair colour with words: a category dot with its name, an error border with its reason.
- **Do** give boxed inputs and other custom form controls the `field-line` border, which keeps 3:1 contrast in both themes.
- **Do** keep text at `ink-3` or stronger, and at 4.5:1 or better on its background.
- **Do** add new actions to `src/lib/commands.ts` first, so the toolbar, palette and shortcut sheet agree. For one that is done with conversations, `src/stores/actions.ts` says when it is offered and what it does.
- **Do** keep controls at 32px and corners at 6px unless this file names another size.
- **Do** design the empty, loading, failed and disabled states along with the main one. Failures say what happened and offer the next step.

### Don't:

- **Don't** use decorative shadows. The pop shadow is only for menus, dialogs, toasts, tooltips, suggestions, the floating composer, and the sidebar when it opens over the mail.
- **Don't** use gradients, glows, glass or background blur anywhere in the interface.
- **Don't** use Deskpost Violet for decoration, headings, unread marks or category labels.
- **Don't** show a category by colour alone.
- **Don't** put raw hex values in components.
- **Don't** make a solid red button. Actions that cannot be undone and lose something real use the danger variant and a dialog that explains the result. Actions that can be undone happen at once.
- **Don't** change text size or row height to show state.
