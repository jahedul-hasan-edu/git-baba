# Git Baba: design system

The approved design system, from 25 December 2026, based on [UI-AUDIT.md](UI-AUDIT.md). [UI_CONSTITUTION.md](UI_CONSTITUTION.md) has the rules for working with it.

Paths are under `src/renderer/`. Codes like C1 or M6 point to audit findings.

**Contents:** [Principles](#principles) · [Decisions for you](#decisions-for-you) · [1 Tokens](#1-design-tokens) · [2 Components](#2-component-standards) · [3 Interaction](#3-interaction-standards) · [4 Layout](#4-layout-standards) · [5 Architecture](#5-component-architecture) · [Moving over](#moving-over)

---

## Principles

1. **Keep the look.** Three themes, violet and blue, small dense text, dark panels, the hourglass refresh icon.
2. **Behave like a desktop app.** Dense rows, right-click menus, keyboard first, docked panels, and window controls that always work.
3. **One way to do each thing.** A new variant needs a job that no existing variant does.
4. **Little text.** A chip, icon or menu before a paragraph. Warnings are one short line.
5. **Reuse names.** Tokens that work today keep their names, so fewer files change.

## Decisions for you

If you approve without comments, I'll use the recommended options.

| # | Question | Recommended | Other option |
| --- | --- | --- | --- |
| D1 | Colour of the main button. Today dialogs use a blue-violet gradient, while Push, Commit and New pull request use solid violet. | **Solid violet everywhere.** Keep the gradient for the logo and progress bars. | A darker gradient everywhere (`#3f6fe6` → `#7a4df0`), so white text is readable |
| D2 | Icons. Today emoji, symbols and drawn icons are mixed. | **Drawn line icons**, starting with the ones already in the app | Keep emoji in dialog titles only |
| D3 | "Hold to merge" button | **Normal button.** The merge dialog is already the confirmation. | Keep holding, only for "Merge anyway" |

---

# 1. Design tokens

## 1.1 Colour

Values marked ● are new or changed. The rest are today's values. Three of those get a clearer name: `--violet` becomes `--selected-line`, `--violet-text` becomes `--selected-text`, and `--cancel-bg` becomes `--neutral`.

| Token | Use | Dusk | Midnight | Light |
| --- | --- | --- | --- | --- |
| `--bg` | Page, sidebar, inputs | `#0f1115` | `#0a0c10` | `#f5f7fa` |
| `--bg-2` | Panels, cards, dialogs, menus | `#151821` | `#10141b` | `#ffffff` |
| `--bg-3` | Hover, inset areas | `#1b1f2a` | `#161b23` | `#f0f2f5` |
| `--bg-4` | Pressed, counts | `#232836` | `#1e242e` | `#e4e8ee` |
| `--border` | Dividers, cards | `#2a3040` | `#232a35` | `#d8dee6` |
| `--border-2` | Menus, dialogs | `#363d50` | `#2f3744` | `#c3cbd6` |
| `--border-control` ● | Inputs, selects, checkboxes | `#646d85` | `#5f6875` | `#808995` |
| `--text` | Main text | `#e6e8ee` | `#f0f3f6` | `#1f2328` |
| `--text-2` | Secondary text, labels | `#a8afc0` | `#9ea7b3` | `#4b5563` |
| `--text-3` ● | Meta, hints, placeholders | `#8a92a6` | `#848d99` | `#5f6674` |
| `--primary` ● | Main button | `#6a5be6` | `#6a5be6` | `#6252e8` |
| `--primary-hover` ● | | `#6f60ec` | `#6f60ec` | `#5444d6` |
| `--primary-press` ● | | `#5f50dd` | `#5f50dd` | `#4a3bc4` |
| `--selected-line` | Active tab, resize handle | `#7b6cf6` | `#7b6cf6` | `#6252e8` |
| `--selected-text` | Icon or link on a selected item | `#cfc8ff` | `#cfc8ff` | `#4a3bc4` |
| `--neutral` | Neutral button | `#2b3242` | `#262c37` | `#e4e8ef` |
| `--neutral-hover` | | `#353d50` | `#303845` | `#d8dee8` |
| `--accent` ● Light | Links, focus ring | `#5b8cff` | `#4493f8` | `#0860c4` |
| `--ok` ● Light | Success, added | `#3ecf8e` | `#3fb950` | `#16702f` |
| `--warn` ● Light | Warning, changed | `#f5b84a` | `#d29922` | `#8a5c00` |
| `--danger` ● Light | Error, deleted | `#e2848c` | `#e2848c` | `#a8434f` |
| `--info` | Information | `#6cc4ff` | `#58a6ff` | `#0550ae` |
| `--danger-fill` ● | Final destructive button | `#b5505b` | `#b5505b` | `#b5505b` |
| `--danger-fill-hover` ● | | `#a04550` | `#a04550` | `#a04550` |

**Made from the colours above with `color-mix`, never typed in by hand:**

| Token | Recipe |
| --- | --- |
| `--selected-bg` | 16% `--selected-line` on `--bg-2` |
| `--ok-bg`, `--warn-bg`, `--danger-bg`, `--info-bg`, `--accent-bg` | 14% of the colour in dark themes, 10% in Light |
| `--ok-line`, `--warn-line`, `--danger-line`, `--info-line`, `--accent-line` | 45% of the colour |

**Same part, another colour per theme.** A theme changes tokens only: no rule is written for one theme.

| Token | Used for | Dark themes | Light |
| --- | --- | --- | --- |
| `--chrome` | Header, status bar, band above the page | `--bg-2` | `--bg` |
| `--raised` | Tile or picker on a card | `--bg-3` | `--bg-2` |
| `--field` | Input | `--bg` | `--bg-2` |
| `--tab-on`, `--tab-on-text` | Open repository tab | `--bg-2`, `--text` | Violet tint, `--selected-text` |
| `--shadow-bar` | Under the header | Dark shadow | Softer shadow |

**Meaning**

- **Violet** = the main action, and where you are.
- **Blue** = links and keyboard focus.
- **Green, amber, red** = status only. Always add an icon or a word, never colour alone.
- **Gradient** (`--brand-a`, `--brand-b`) = logo and progress bars.

**Data colours** stay separate from the interface colours: the 8 branch colours (today copied in 5 files), the contribution map, diff lines and code. Use branch colours for dots and lines, not for text.

**Contrast, calculated.** Text needs 4.5:1. Control borders need 3:1.

| Pair | Today, lowest | Proposed, lowest |
| --- | --- | --- |
| White on main button, all states | 3.16 | 4.60 |
| White on final danger button, all states | 2.65 | 4.93 |
| `--text-3` on any background | 3.39 | 4.64 |
| `--text-3` on a selected row | 3.35 | 4.58 |
| Status text on its own tint, page or panel | 3.99 | 4.62 |
| Input border on page or panel | 1.52 | 3.27 |

## 1.2 Typography

Nothing gets bigger than 13px, except display numbers. Weight and colour show the hierarchy.

| Role | Size | Weight | Colour |
| --- | --- | --- | --- |
| Page title, dialog title | 13 | 700 | `--text` |
| Section title, field label | 13 | 600 | `--text` |
| Button, tab, menu item | 13 | 500 | By variant |
| Body | 13 | 400 | `--text` |
| Meta, hint, badge, table header | 12 | 400 or 600 | `--text-2` or `--text-3` |
| Code, paths, SHAs | 12 mono | 400 | `--text` |
| Display number | 28 | 700 | `--text` |

| Token | Value | Change |
| --- | --- | --- |
| `--fs-xs` | 12px | Kept. Smallest size in the app |
| `--fs-sm` | 13px | Kept |
| `--fs-display` ● | 28px | New name for `--fs-3xl` |
| `--fs-code` ● | 12px | Not used now. It was the text size of the diff focus view, which is gone |
| `--fs-md`, `-lg`, `-xl`, `-2xl` | 13px | Removed. They already equal `--fs-sm`, so nothing changes on screen |

- Fonts (`--font-sans`, `--font-mono`) and line heights (1.5, 1.3, 1.2) stay as they are.
- Use sentence case everywhere: "Create repository". Capitals only for sidebar group titles.
- Numbers that line up or change use `tabular-nums`.

## 1.3 Spacing

| Token | Value | Use |
| --- | --- | --- |
| `--s-1` | 2px | Inside segmented controls |
| `--s-2` | 4px | Label to field, between chips |
| `--s-3` | 6px | Icon to label |
| `--s-4` | 8px | Between buttons, row padding |
| `--s-5` | 12px | Card padding, between fields and cards |
| `--s-6` | 16px | Page and dialog padding |
| `--s-7` | 24px | Between sections |

- 63% of today's spacing values are already on this scale, and 98% are on it or within 2px.
- **10px is left out on purpose.** It is common (about 14% of values), but choosing between 8, 10 and 12 is what made spacing drift. Gaps of 10 become 8, and padding of 10 becomes 12.

## 1.4 Border radius

| Token | Value | Use |
| --- | --- | --- |
| `--radius-sm` | 4px | Checkbox, parts inside a control |
| `--radius-md` | 6px | Buttons, inputs, rows, menu items |
| `--radius` | 8px | Cards, menus, toasts, notices |
| `--radius-lg` | 12px | Dialogs |
| `--radius-full` | 999px | Badges, chips, avatars |

## 1.5 Shadows and elevation

Only things that float have a shadow. Cards, rows, headers and buttons use a border or background.

| Level | Token | Dark themes | Light | Use |
| --- | --- | --- | --- | --- |
| 0 | None | | | Everything in the page |
| 1 | `--shadow-pop` | `0 16px 40px rgb(0 0 0 / .5)` | `0 16px 40px rgb(31 35 40 / .18)` | Menus, tooltips, toasts |
| 2 | `--shadow-dialog` | `0 24px 60px rgb(0 0 0 / .5)` | `0 24px 60px rgb(31 35 40 / .22)` | Dialogs |

## 1.6 Component dimensions

| Token | Value | Use |
| --- | --- | --- |
| `--size-sm` | 26px | Row and toolbar buttons, menu items, file and tree rows |
| `--size` | 32px | Buttons, inputs, selects, tabs, sidebar and list rows |
| `--size-lg` | 48px | Two-line rows |

| Item | Size |
| --- | --- |
| Icon | 16, or 14 in 26px controls |
| Checkbox, radio | 16 |
| Avatar | 20, 28 or 40 |
| Title bar, header, status bar | 34, 46, 26 (as today) |
| Sidebar, collapsed | 262, 48 (as today) |
| Side panel | 200 to 440, user can resize |

Today's buttons are about 33.5px and inputs about 35.5px, so side by side they don't line up. Both become 32.

## 1.7 Z-index

| Token | Value | Use |
| --- | --- | --- |
| `--z-sticky` | 10 | Sticky headers inside a scroller |
| `--z-bar` | 20 | App header, status bar, docked terminal |
| `--z-dialog` | 100 | Dialogs. The last one opened is on top |
| `--z-pop` | 200 | Menus, selects, popovers |
| `--z-toast` | 300 | Toasts |
| `--z-tip` | 400 | Tooltips |
| `--z-titlebar` | 500 | Title bar, always on top |

- Anything that floats is drawn in `document.body`, so a parent can't trap it.
- Inside one component, use 0 to 3 with `isolation: isolate`.
- Every overlay starts below the title bar. This fixes the expanded terminal (M13).

---

# 2. Component standards

## 2.1 Buttons

| Variant | Use | Look |
| --- | --- | --- |
| `main` | The one main action in a view or dialog | Violet, white text |
| `neutral` (default) | Cancel, Close, Back, other actions | Grey fill |
| `quiet` | Row and toolbar actions | No fill until hover |
| `danger` | Starts something destructive | Red text, thin red border, as today |

`danger` has one stronger form, `solid`, for the final button in a danger dialog.

**One style per word:**

| Label | Variant |
| --- | --- |
| Cancel, Close, Back, Done | `neutral` |
| Create, Commit, Push, Merge, Save, Connect | `main` |
| Copy, Open, Show, Refresh, Retry, Undo | `quiet` in rows and toolbars, `neutral` elsewhere |
| Delete, Discard, Remove, Revoke, Abort | `danger`, or `solid` in the final dialog |

- At most one `main` button is visible per view, and one per dialog.
- **`IconButton`** is square, 26 or 32px. `label` is required and gives both the accessible name and the tooltip (H7). With `round` it is a circle with a border, only for the 32px buttons in a panel's top bar, such as Back, Newer, Older and ⋯ of a commit.
- **Split button:** a normal button with an attached arrow that opens a `Menu`.
- **Toggle:** `aria-pressed`, shown with `--selected-bg`.

## 2.2 Inputs

| Part | Standard |
| --- | --- |
| Box | 32px high, `--bg`, 1px `--border-control`, 6px radius, 8px side padding |
| `Field` | Label above, then input, then one line for a hint **or** an error |
| Error | Red border, short text below, `aria-invalid`, linked to the input |
| Search | Search icon, × to clear, Escape clears first and closes second. `bare` in a narrow bar: without the icon and × |
| Text area | At least 3 lines, resizes vertically |
| Mono | Branch names, paths, URLs and keys use `--font-mono` |

- Every input has a label. If there is no room for one, use `aria-label`. A placeholder is not a label.
- Check on blur, then again on each change after the first error. Don't show an error while someone is still typing for the first time.
- **Checkbox** for a choice you submit. **Switch** for a setting that applies at once.

## 2.3 Selects

- Use the existing `Select` for a value and `BranchPicker` for branches. Both already have keyboard support.
- They look like an input with an arrow. The list uses the `Menu` look and 26px rows.
- Search appears with more than 7 options, as today.
- With 2 to 4 short options, use `Segmented` instead.

## 2.4 Dropdowns and context menus

One `Menu` replaces about 18 menu styles. It is placed by the existing `menuFit.ts`.

| Part | Standard |
| --- | --- |
| Box | `--bg-2`, `--border-2`, 8px radius, 4px padding, `--shadow-pop`, 200 to 320px wide |
| Item | 26px: icon, label, shortcut on the right |
| Order | Common actions, divider, less common, divider, destructive last in red |
| Opens from | A ⋮ button, right-click, or Shift+F10. All three show the same items |

- Use ⋮ everywhere, not ⋯. Add "…" to a label only when it opens a dialog.
- Disabled items stay visible, with the reason in the tooltip.
- A menu in a bar or panel that would cut it off gets `from`, its button. It then lies over the whole window, under the button or above it.
- **`Popover`** is the same box for other content, such as filters or access details.
- **`MenuActions`** is the row of up to three actions under a dropdown to pick from: Create, Clone, Existing under the repositories; Create, Merge, Stash under the branches.
- In a menu of open things (tabs, terminals), `onRemove` puts a × at the end of the row. Closing one keeps the menu open.

## 2.5 Dialogs

| Size | Width | Height | Use | Moves here |
| --- | --- | --- | --- | --- |
| `sm` | 520 | Fits content | Confirmations, short forms | 520, 640 |
| `md` | 760 | Fits content | Normal forms, clone, create | 760 |
| `lg` | 1100 | Fixed, up to 720 | Lists with details, accounts, pull | 1040, 1100, 1240 |
| `full` | Window minus 24px | Same | Diffs, history, compare, expanded terminal | 1200, 1480, 1560 |

- `size` is the only way to set the size. The `.modal:has(…)` rules go away (M1).
- **Header:** title on the left, × on the right. Icon only if it adds meaning. `sub` is a line under the title, such as the branches it is about; the header then has no line below it.
- **Body:** 16px padding and the only part that scrolls.
- **Footer:** on the right, Cancel then the main action. Extra actions go on the left.
- **2 to 4 ways to go on** are `ActionRow`s in the body: icon, title, one short note. A click runs it, so the footer has only Cancel. The recommended one is `variant="main"` with a badge; one that can't be used stays, with a lock and the reason as its note.
- A dialog may open an alert dialog on top. Don't go deeper than that.
- **Warnings go in the body**, right above the footer, using `Notice`. Never in a toast (C1).

**`Notice`** keeps today's `.banner` look: tinted box, thin border, icon, one line and an optional button. Tones are `info`, `ok`, `warn` and `danger`. Warnings can't be dismissed.

## 2.6 Alert dialogs

Three levels replace eight ways to confirm (M2).

| Level | When | What the user sees |
| --- | --- | --- |
| 1. Undo | The app can already reverse it | No dialog. It happens, and a toast offers **Undo** |
| 2. Confirm | Local work is lost, or there is no undo | `sm` dialog, danger notice, `solid` button |
| 3. Type to confirm | Permanent on a server | Level 2, plus typing the name |

- **Title** says what happens: "Discard 3 files". **Button** repeats the verb: "Discard". Never "OK" or "Yes".
- One line for what is lost, then the affected items in a short list.
- Focus starts on **Cancel**, so a stray Enter is safe.
- Uses `role="alertdialog"`. The native `window.confirm` is not used.

## 2.7 Drawers and docked panels

**No slide-over drawers.** The app has none today, and they hide the work behind them. Use docked panels, which suit a desktop window.

| Panel | Side | Example |
| --- | --- | --- |
| Side panel | Right | Changes, file details |
| Bottom panel | Bottom | Terminal, opened from its icon in the status bar, which stays selected while one is open. × asks, then ends every terminal in it; minimize only hides them. More than three terminals: the tabs become one dropdown. Each shell has its own icon, in the menu and on its tab |

- Panels push content and never cover it. They don't trap focus.
- Drag the edge to resize, double-click to reset. The edge can also be focused and moved with arrow keys.
- Size and open state are remembered.

## 2.8 Tooltips

| Use | How |
| --- | --- |
| Icon button | Styled tooltip: name plus shortcut. Appears after 500ms, or at once on keyboard focus |
| Cut-off text | Native `title` with the full text |
| Disabled control | The reason |

- One short line. No buttons or links inside.
- Never the only place for something the user must know.

## 2.9 Toast notifications

Toasts are only for **results of something that finished**.

| Type | Stays |
| --- | --- |
| Success, info | 5s |
| With a button, such as Undo | 10s |
| Error from background work | Until closed |
| Progress | Until done, then turns into the result |

- Bottom right, 12px above the status bar. Today they overlap it by 10px, from reading the CSS.
- At most 3 at once. The timer pauses on hover and focus. Every toast has ×.
- One line and one button. No toast if the result is already visible, such as a file moving to Staged.
- A newer version of the app isn't a toast: "1.2.0 available" stands next to the version in the status bar until the app closes.

## 2.10 Tables and lists

| Use | For |
| --- | --- |
| `ListRow` | Pull requests, runs, commits, files, branches |
| `table.list` | Real columns that people compare, such as history or permissions |

**`ListRow`:** icon, title, meta, actions. 26, 32 or 48px high.

- The title is a real button that fills the row, so a click anywhere works and the keyboard works too (H3).
- Row actions appear on hover **and** focus, and are also in the row's menu.

**`table.list`:** 12px sticky header, 32px rows, a line between rows, no zebra stripes. Numbers align right. Long text is cut with "…" and the full text is in `title`. File and folder names lose their middle, not their end: `MiddleText`.

It stays a CSS class. With 8 tables in the app, a table component isn't worth it.

## 2.11 Cards

- `--bg-2`, `--border`, 8px radius, 12px padding, no shadow.
- Use a card to group settings or a summary. Don't put a card inside a card; use a divider.
- For a list of things, use rows, not cards.
- A clickable card follows the `ListRow` rule: its title is the button.

## 2.12 Tabs

| Component | For | Look |
| --- | --- | --- |
| `Tabs` | Different content in the same place | 32px, 2px `--selected-line` underline |
| `Segmented` | Same content shown differently, or 2 to 4 choices | 26 or 32px box, selected part filled |

- Counts go in a badge after the label.
- Tabs that don't fit scroll sideways. They don't wrap.
- Repository tabs in the header keep their own shape. They are documents, not page tabs.

## 2.13 Small parts

| Part | Standard |
| --- | --- |
| `Badge` | 18px, 12px text, tinted. Tones: neutral, ok, warn, danger, info |
| `Avatar` | Image or initials. One colour per person across the app |
| `EmptyState` | Icon, one line, one button. No paragraph |
| `Breadcrumb` | The only breadcrumb: 26px arrows, the page you are on in the colour of the selected repository tab. Too narrow: the middle folds into "…" |
| `MiddleText` | File and folder names: "my_long…name.txt" when there is no room, in full when there is |
| `ChangeIcon` | Before the name of a changed file, instead of a word: new, modified, deleted, renamed, in the colours of the Changes list. A folder with changes gets a dot |
| `Icon` | 16px box, 1.5px line, current text colour. Never an emoji or a symbol: add a drawing to `Icon.tsx` |

---

# 3. Interaction standards

## 3.1 States

| State | Buttons | Rows, menu items, tabs | Inputs |
| --- | --- | --- | --- |
| Hover | Hover colour | One background step up | Border `--text-2` |
| Focus | Ring outside | Ring inside | `--accent` border and ring |
| Active | Press colour | `--bg-4` | |
| Selected | `--selected-bg` | `--selected-bg` | |
| Disabled | 50% opacity | 50% opacity | 50% opacity |

- **Focus ring:** `2px solid var(--accent)` with a 2px gap, on `:focus-visible`, in every theme. Never remove it without a replacement.
- **Hover changes colour only.** Nothing lifts, grows or glows. Today 41 rules move things on hover.
- **Disabled:** if the reason isn't obvious, use `aria-disabled` so it can still be focused, and explain in the tooltip.
- **Cursor:** arrow for buttons, rows and tabs, as in native apps. Hand for links only.
- **Motion:** one speed, `150ms ease-out`, for opening and closing. Loops only for work in progress. Reduced motion turns both off.

## 3.2 Loading

| Situation | Show |
| --- | --- |
| Under 200ms | Nothing, to avoid a flash |
| Opening a repository | `AppLoader`: Baba in the middle of the lightly blurred app, then "Ready" |
| The action of a dialog, or its first load | The dialog steps aside for the same `AppLoader`, with one short line such as "Merging feature/login into main" |
| First load of a page or panel | `Loading`: Baba and one short line |
| A part of a dialog that stays open | `Loading`: only the line of text |
| Something small in a line of text, a row or a badge | `Spinner`, or `BabaMini` in place of the icon |
| A CI job or check | Running: Baba. Queued or waiting: a clock. Done: its result |
| Refresh | Keep the old content. A small Baba replaces the refresh icon |
| Button action on a page | A small Baba replaces the icon. Same label, same width |

- The hourglass stays as the refresh and retry icon. It is part of the app's character.
- **Never a Baba inside a dialog.** `Modal`, `Button` and `Loading` see to it: pass `busy` and `working` to `Modal`, or `working` to `ConfirmDialog`. Anything else that keeps the app waiting calls `useTask` (`services/loader.ts`).
- Baba is the only loader: no circular spinners, no skeletons, no shimmer. Nothing else turns; a test checks it. The ring in its hand fills up only when the progress is real.
- Loading text only if it says something useful: "Fetching origin", not "Loading…".

## 3.3 Keyboard

| Key | Does |
| --- | --- |
| Tab | Next control or region. A list, tab bar or menu is one stop |
| Arrows | Move inside a list, tree, menu or tab bar |
| Home, End | First, last |
| Enter | Open or run |
| Space | Tick, stage, or toggle |
| Escape | Close the top layer **only** (H2) |
| Delete | Discard or delete the selected item, with confirmation |
| Shift+F10, Menu key | Open the item's menu |
| Ctrl+Enter | Submit from a multi-line field |

- **Changed files beside their diff** (the files of a commit): ↑ and ↓ go from file to file, also from the search field, and unfold what is in the way. ← and → fold and unfold, Page Up and Page Down scroll the diff while the list keeps the keyboard. Only the folders of the picked file start unfolded.
- Ctrl means Cmd on macOS.
- Single-letter shortcuts work only when their list is in use. They stop while a dialog or menu is open or someone is typing.
- All shortcuts live in one list. The handlers and the shortcuts window both read it, so they can't disagree (M11).

## 3.4 Dialog behaviour

| Event | Result |
| --- | --- |
| Opens | Focus goes to the first field, or to Cancel in danger dialogs |
| Tab | Stays inside |
| Escape or × | Closes. If something was typed, asks first |
| Click outside | Nothing |
| Working | Out of sight, and Baba stands in the middle of the app. If the work can be stopped, a button under Baba and Escape stop it |
| Closes | Focus returns to the control that opened it |
| Fails | Comes back with the input and the focus as they were, and shows the error inside |

The title names the dialog for screen readers. The title bar keeps working.

## 3.5 Error and success feedback

| What happened | Where it shows |
| --- | --- |
| A field is wrong | Under the field |
| An action in a dialog failed | `ErrorPanel` in the dialog |
| A page or list failed to load | `ErrorPanel` in its place, with Retry. Never as "empty" (H4) |
| A refresh failed | Keep the old content, with a small `Notice` above it |
| Background work failed | Toast that stays |
| Something unexpected | The existing global error dialog |
| It worked, and you can see it | Nothing more |
| It worked, and you can't see it | One-line toast |

Errors say what happened, then what to do. Technical details stay folded, as `ErrorPanel` does today.

---

# 4. Layout standards

## 4.1 Application shell

```text
┌──────────────────────────────────────────────┐
│ Title bar                                 34 │  drag area, menus, window controls
├──────────────────────────────────────────────┤
│ Header: repository tabs                   46 │
├──────────┬──────────────────────┬────────────┤
│ Sidebar  │ Page                 │ Side panel │
│ 262 / 48 │                      │ 200–440    │
│          │                      │            │
├──────────┴──────────────────────┴────────────┤
│ Terminal, when open                          │
├──────────────────────────────────────────────┤
│ Status bar                                26 │
└──────────────────────────────────────────────┘
```

- The structure stays as it is. Only spacing and states change.
- The smallest window is 900×600. Every page and dialog must work at that size.
- Turn off the browser's right-click menu, except in text fields and on selected text.
- Interface text can't be selected. Content can: SHAs, paths, code, messages and errors.

## 4.2 Sidebar

- 32px rows, 16px icons, 8px side padding, 6px radius.
- The current page has `--selected-bg` and `aria-current="page"`.
- Two levels at most. Groups can be folded, and the state is remembered while the repository's tab is open.
- A tab opened for the first time has only Branch unfolded, with its History selected; in a linked worktree's folder it is Worktree instead.
- **A picked commit** (side panel): a bar with Back, Newer, Older and ⋯, then title, author, age and SHA, then its files. The title opens the rest: description, branch, tags, parents, release. The tree has one level: every folder with changes by its own name, with its parent only when two have the same name.
- When collapsed to 48px, it shows icons with tooltips.

## 4.3 Header

- **App header:** repository tabs and global tools only.
- **Page header:** one row, 32px controls. Title (`h1`) on the left, then filters, then actions on the right, with the main action last.
- Tabs go directly under the page header.
- If there isn't enough room, less important actions move into ⋮. The header doesn't wrap.

## 4.4 Page containers

| Container | Max width | Use |
| --- | --- | --- |
| `full` | None | History, changes, code, lists, pull request |
| `page` | 1100 | Settings, overview, help |
| `center` | 520 | Empty, sign-in and error pages |

These replace the inline widths 620, 960 and 1300.

## 4.5 Content spacing

| Between | Space |
| --- | --- |
| Window edge and content | 16 |
| Sections | 24 |
| Cards, fields | 12 |
| Buttons | 8 |
| Title and its content | 8 |
| Label and field | 4 |

**Narrow areas:** measure the pane, not the window, because the sidebar and panels change the space. The app already uses container queries in places. Two steps replace 13: below 760 is one column, and below 1100 the extra column is hidden or stacked.

## 4.6 Scrolling

- The window never scrolls. Each pane has one scroller.
- Headers, tabs and footers sit outside the scroller, or stick to its top.
- Scrollbars look the same everywhere and are visible. Only tab strips may hide them.
- Lists reserve the scrollbar's space, so content doesn't jump.
- Scrolling in a menu or dialog doesn't move the page behind it.
- Going back to a list restores its position and selection.
- Long lists: measure with a large repository before adding virtual scrolling.

---

# 5. Component architecture

## 5.1 Organisation

```text
src/renderer/
  components/
    ui/          shared parts, know nothing about Git
    …            shared app parts (BranchPicker, DiffViewer, …)
  dialogs/       as today
  pages/         as today
  styles/
    tokens.css   section 1 of this document
    ui.css       styles for components/ui
  styles.css     existing styles, shrinks over time
```

| In `components/ui/` | From |
| --- | --- |
| `Button`, `IconButton`, `Field`, `Notice`, `Menu`, `Popover`, `Tabs`, `Segmented`, `ListRow`, `EmptyState`, `ActionRow`, `Badge`, `Breadcrumb`, `MiddleText`, `Tooltip`, `Icon`, `Baba`, `Loading` | New |
| `Modal`, `ConfirmDialog`, `Select`, `ErrorPanel`, `Toast` | Moved and improved |
| `Avatar` | Replaces about 7 versions |
| `useTopLayer` | One hook for Escape, outside click and focus. Used by `Modal`, `Menu`, `Popover` and `Select` |

- **Not a component:** cards, tables, rows and stacks stay plain CSS classes.
- **When to add one:** the same thing is needed in 3 places, or it has keyboard behaviour that is easy to get wrong.
- `useAsync` and `useGh` become one hook that keeps old data when a refresh fails.
- `format.ts` holds all dates, sizes and counts.
- No new dependencies.

## 5.2 Variants

| Prop | Values | Used by |
| --- | --- | --- |
| `variant` | `main`, `neutral`, `quiet`, `danger` | `Button`, `IconButton` |
| `variant` | `main`, `neutral` | `ActionRow` |
| `tone` | `neutral`, `info`, `ok`, `warn`, `danger` | `Notice`, `Badge`, `Toast` |
| `size` | `sm`, `md` (default) | `Button`, `IconButton`, `Segmented`, `ListRow` |
| `size` | `sm`, `md`, `lg`, `full` | `Modal` |
| `size` | `md` (default) in a panel, `lg` in a dialog | `ActionRow` |
| `busy` | true, false | `Button`, `Modal` |
| `round` | true, false | `IconButton` in a panel's top bar |

- Two-line rows are `ListRow` with `meta` on its own line, not another size.
- Shared parts take no `style` prop. `className` is for position only, not for look.

## 5.3 Naming

| Thing | Rule | Example |
| --- | --- | --- |
| Component | What it is | `ListRow` |
| Dialog | Action + `Dialog` | `DeleteBranchDialog` |
| Token | `--group-role` | `--primary-hover` |
| Shared class | `ui-` + part | `ui-btn`, `ui-btn-danger` |
| Page class | The page's prefix, as today | `prd2-row` |
| State | HTML or ARIA attribute, not a class | `[aria-selected="true"]` |

`ui-` is not used anywhere today. Old rules can't change the new parts, and old and new can live side by side.

## 5.4 Styling

1. Colours, font sizes, shadows and layers come from tokens. No raw values outside `tokens.css`.
2. Themes change tokens only. No `[data-theme]` rules for single components.
3. Inline `style` only for values calculated while running, such as a dragged width.
4. No `!important`, and no styling a parent through `:has()`.
5. Page CSS places shared parts. It doesn't restyle them.

**Keeping it that way:** `npm run check:ui` checks these rules before every build (see [UI_CONSTITUTION.md](UI_CONSTITUTION.md#what-the-build-checks)). Its limits may go down, never up.

---

# Moving over

The order is the one from the audit. Each phase can be reviewed and released on its own.

| Phase | From this document |
| --- | --- |
| 1. Safety | `Notice`, `useTopLayer`, `Modal` focus, errors not shown as empty |
| 2. Tokens | Section 1. Old names point to the new values until they are unused |
| 3. Buttons and dialogs | 2.1, 2.5, 2.6 |
| 4. Shared controls | The rest of section 2, one screen at a time |
| 5. Desktop | Title bar, shortcuts, tooltips, right-click menu |
| 6. Clean-up | Remove unused files and CSS, one `format.ts` |

**What people will notice**

- Dialog buttons change from gradient to violet.
- Input borders and grey text get a little clearer.
- Rows and buttons shift by 1 to 4px.
- Buttons no longer lift on hover, and the cursor stays an arrow.

**Different from the audit, and why**

| Audit | Here | Why |
| --- | --- | --- |
| Three shadows | Two | Menus and toasts look the same |
| Radius 6, 8, 12 | Also 4 | Needed for parts inside a 6px control |
| `DataTable` component | CSS class | Only 8 tables |
| Hourglass listed as another loading style | Kept for refresh | It is the app's refresh icon, not a busy sign |

## Limits

- Contrast is calculated from the token values. I viewed the buttons, inputs, rows, badges and notice in all three themes on a scratch page, not in the app.
- Counts come from the audit's scripts and are close, not exact.
- Not tested: screen readers, macOS, and display scaling.
