# Sortwren brand

**Sortwren** is one word with one capital. A wren is a small bird that keeps to itself and keeps its territory in order. The app does the same for mail, on your own computer.

In one sentence: _Mail that sorts itself, on your computer._

## Marks

The mark is a wren whose raised tail is three bars, sorted from short to tall.

| File                                  | Use                                                                     |
| ------------------------------------- | ----------------------------------------------------------------------- |
| `mark.svg`                            | The mark alone, 24 px and larger                                        |
| `mark-small.svg`                      | Under 24 px, such as the sidebar and the favicon                        |
| `lockup-light.svg`, `lockup-dark.svg` | Mark and name, for light and for dark backgrounds                       |
| `icon.svg`, `icon-macos.svg`          | Sources for `src-tauri/icons`. The macOS one has the margin Apple wants |

- Leave space around the mark at least as wide as its tail.
- Use one colour: the accent, the text colour, or white on the accent.
- Do not redraw, tilt or outline it, or place it on a busy photo. The lockup's letters are outlines, so do not retype the name beside the mark.

To rebuild every app icon: `pnpm tauri icon brand/icon.svg`. That overwrites `src-tauri/icons`; do the macOS icon from `icon-macos.svg`.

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

Do not claim to be the only local-first mail app, or the only one that takes your own AI key: others do each. Having both, with every AI request shown before it leaves, is what sets Sortwren apart. Do not promise what a provider does with data after receiving it. Say what Sortwren asks for, and link to the provider's policy.
