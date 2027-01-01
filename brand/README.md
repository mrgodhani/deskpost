# Deskpost brand

**Deskpost** is one word with one capital. It is post at your desk: a mail app on your own computer.

In one sentence: _Your email in one app, on your own computer._ Say first that it is a mail app. That it sorts mail, and says why, comes after that.

Up to version 0.1.1 the app was called Sortwren, and its mark was a wren. Use neither again, except in old release notes.

## Marks

The mark is a D whose left side folds in, like the flap of an envelope. It has two colours.

| File                                  | Use                                                                     |
| ------------------------------------- | ----------------------------------------------------------------------- |
| `mark.svg`                            | The mark alone, at any size                                             |
| `lockup-light.svg`, `lockup-dark.svg` | Mark and name, for light and for dark backgrounds                       |
| `icon.svg`, `icon-macos.svg`          | Sources for `src-tauri/icons`. The macOS one has the margin Apple wants |

| Ground                       | D         | Fold      |
| ---------------------------- | --------- | --------- |
| Light                        | `#5b5fc7` | `#a7abf0` |
| Dark                         | `#f1f2ff` | `#8d92ea` |
| The violet of the app's icon | `#ffffff` | `#b9bcf5` |

- Leave space around the mark at least as wide as its fold.
- Do not redraw, tilt or outline it, give it other colours, or place it on a busy photo. The lockup's letters are outlines of Hanken Grotesk, so do not retype the name beside the mark.
- The same two paths are in `src/components/ui/Logo.vue`, `public/favicon.svg` and the pictures of the mail path in `docs/images`. `tests/names.test.ts` compares them. The website has copies of the files here.

To rebuild every app icon, run `pnpm tauri icon brand/icon.svg -o <folder>` and copy the files that `src-tauri/icons` has. Do the same with `icon-macos.svg` for `icon.icns` alone.

## Colour and type

| Role                       | Light     | Dark      |
| -------------------------- | --------- | --------- |
| Accent, for buttons        | `#5b5fc7` | `#6266d4` |
| Accent, for text and links | `#4a4eb8` | `#b1b4f8` |
| Text                       | `#1c1d21` | `#e6e9f5` |
| Surface                    | `#ffffff` | `#0a0f1e` |

Violet marks what is selected, focused or the main action, and nothing else. Category colours always come with their name. The typeface is Inter. `src/styles.css` holds the full set and is the source of truth.

## Voice

Plain, exact and calm. Say what happened and what to do next.

| Write                                                             | Not                               |
| ----------------------------------------------------------------- | --------------------------------- |
| In Money because the subject says "invoice"                       | Smart AI magic sorted this!       |
| "Invoice" was not sent. The server refused the password.          | Oops! Something went wrong        |
| AI is off until you add a key                                     | Privacy guaranteed                |
| Sent straight from this computer to the provider you chose        | Military-grade secure AI          |

Do not claim to be the only local-first mail app, or the only one that takes your own AI key: others do each. Sorting with a reason is what sets Deskpost apart. Do not write that every AI request is shown first: automatic sorting, if a person turns it on for an account, sends without a preview. Do not promise what a provider does with data after receiving it. Say what Deskpost asks for, and link to the provider's policy.
