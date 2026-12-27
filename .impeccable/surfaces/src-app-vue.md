---
version: 1
slug: "src-app-vue"
primary_target: "src/App.vue"
related_targets: []
---

# Sortwren desktop app

- **Scope:** the whole app window: mail, composer, settings, first run.
- **Mode:** Operate.
- **Audience:** solo professionals and privacy-first people with heavy mail volume across several accounts.
- **Job:** see what needs me, deal with it, clear the rest, and always know what left this computer.
- **Constraints:** light and dark both first-class; full keyboard operation; WCAG 2.2 AA; no network requests from the interface; sample mail is synthetic and labelled.

## Direction contract

- **THESIS:** The familiar three-column mail app, executed at the level of Linear and Notion. It refuses novelty and spends its effort on alignment, states, density and speed.
- **OWN-WORLD:** Cool neutral greys with one violet accent (#5b5fc7 family) reserved for selection, focus and the main action. Inter, self-hosted. 1px rules, 6-8px radii, no decorative shadow. Categories are small coloured dots with a text label, never colour alone. Dark is a designed theme, not an inversion.
- **STORY:** Mail arrives already sorted. Open a message, act from the toolbar or one key, undo if wrong. Every category says why. Any AI request shows its contents, destination and estimated cost before it is sent.
- **FIRST VIEWPORT:** Sidebar 232px (account switcher, New message, mailboxes, categories, sync state); message list 380px with category tabs and search; reading pane with a persistent grouped action toolbar (reply, reply all, forward | archive, delete, snooze | favourite, unread, category | AI | more), then subject, sender, reason line, message, reply box. Primary action: New message, top of the sidebar.
- **FORM:** The category standard, taken by the user in the second direction round. seed:70474e1000f310e5. Chosen words: "I like \"The usual\" but it must include robust toolbar action bar when viewing email and must support dark mode. It must look professional like Linear or Notion."
- **FINISH:** "unreviewed and undocumented is unfinished; this build ends with the finish review, the verdict, DESIGN.md, and every shipping raster carrying its provenance"

## Open decisions

Pricing, licence, Google and Microsoft OAuth registrations, code-signing certificate, Microsoft Store account.
