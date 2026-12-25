# Git Baba: UI audit

25 December 2026 · branch `develop` at `6015025` · no app code was changed

Paths are under `src/renderer/` unless they start with `src-tauri/`.

## Summary

The app has good foundations: one `Modal`, one `ErrorPanel`, one `Select`, and one stylesheet with colour and font tokens. The problem is that screens often go around them. The same job (a menu, a tab bar, an empty state, a "Remove" button) is built many times with slightly different sizes, colours and behaviour.

One issue should be fixed first because it can cost users their work: **warnings in confirmation dialogs appear outside the dialog, can be dismissed, and don't come back.**

| Severity | Count | Meaning |
| --- | --- | --- |
| Critical | 1 | A user can lose work, or approve something without seeing the warning |
| High | 7 | Blocks some users, reports the wrong state, or is inconsistent on most screens |
| Medium | 13 | Noticeable inconsistency, or costly to maintain |
| Low | 7 | Clean-up and polish |

**How each finding was checked**

- **Seen**: I ran the real component in a small test page with a fake backend.
- **Code**: I read the source, but did not see it running.
- **Count**: a script counted it. Treat the numbers as close, not exact. Screen counts leave out 11 files the app never loads (see L1). Counts of `styles.css` cover the whole file.

---

## Critical

### C1. Danger warnings appear outside the dialog · Seen

`Snack` always draws in the bottom-right corner of the window, even when a dialog uses it. In a 1024×768 test of "Discard Changes", the dialog ended at y=545 and its warning, "permanently lost. This cannot be undone.", started at y=674.

- After dismissing the warning with ×, the dialog stayed open and **Discard** still worked.
- The comment in `Snack.tsx` says × hides it "until the content changes". The code never shows it again while that dialog is open.
- In the branch merge dialog, the "Merge anyway" checkbox is inside one of these corner notices. Dismissing the notice also hides the checkbox.

| Affected | What is misplaced |
| --- | --- |
| `components/Snack.tsx` | The cause |
| `dialogs/ConfirmDialog.tsx:57-65` | Impact text of danger confirmations |
| `components/github/SecureActionDialog.tsx:78-83` | Impact text for deleting a repository, secret or key |
| `dialogs/BranchDialogs.tsx:661-666` | "Commits exist only on what you are deleting" |
| `dialogs/BranchMergeDialog.tsx:401+` | Merge blockers, fix buttons, "Merge anyway" |
| `pages/github/MergeDialog.tsx:170-171` | "Already merged" and "closed" notices |

**Recommendation:** add an inline `Notice` that sits in the dialog body and can't be dismissed when it is a warning. Keep the corner stack for results of finished actions only. There are 59 `Snack` uses to sort.

---

## High

### H1. Dialogs don't manage keyboard focus · Seen

After opening a confirmation, focus stayed on the page button behind it, and that button could still be focused. The dialog also has no accessible name, so a screen reader announces only "dialog".

- **Affected:** `components/Modal.tsx`, so every dialog that uses it. About 41 `autoFocus` uses partly hide the problem.
- **Recommendation:** in `Modal`, move focus in on open, keep Tab inside, return focus on close, and link the title as the name. One file fixes them all.

### H2. Escape closes a menu and the window behind it · pattern Seen, screen Code

The key menu in Manage accounts closes on Escape without stopping the key from reaching the dialog, so one press should close the whole window. I tested the same pattern with a `Pill` menu inside a `Modal`, and one Escape closed both.

- **Affected:** `pages/account/settings/KeysPage.tsx:160-175`, which is inside the dialog at `App.tsx:56`. `components/github/Pill.tsx:13` has the same handler, but today it is used only on pages.
- **Recommendation:** one shared "top layer" hook, so Escape closes only the top item. `RefChip` and `DiffViewer` already handle this correctly.

### H3. Many controls work only with a mouse · Count

70 clickable elements are plain `div`, `span` or similar, with no role, tab stop or key handler. Another 19 are partly done.

- **Main rows:** `pages/github/PrList.tsx:404`, `pages/github/ActionsTab.tsx:215`, `components/FileList.tsx:60`, `pages/code/CodePage.tsx:564-723`, `pages/history/CommitFilesExplorer.tsx:260,304`
- **Tabs and menus:** `pages/account/AccountCenter.tsx:106`, `components/RepoSwitcher.tsx:406-435`, `pages/ChangesPage.tsx:765-786`, `pages/workspace/WorktreeRail.tsx:288`
- **Note:** some lists also have page-level J/K keys, so they are not completely unreachable.
- **Recommendation:** use real `<button>` elements in shared `Menu`, `Tabs` and `ListRow` components.

### H4. Failed loads look like empty data · Code

Some requests turn an error into an empty list, so "could not load" looks the same as "there is nothing".

- **Affected:** `components/RepoSyncBar.tsx:116,198`, `components/SignInAs.tsx:38`, `dialogs/AddAccountDialog.tsx:776`, `dialogs/QuickMergeDialog.tsx:44`, `dialogs/RepoActionDialogs.tsx:225,305`, `pages/code/AboutPanel.tsx:84`, `pages/history/CommitActions.tsx:575`, `pages/history/CompareStudio.tsx:95`, `pages/TokenPage.tsx:86`
- **Related:** after a failed refresh, `useAsync` keeps the old data and `useGh` clears it.
- **Recommendation:** use one loading/error/empty wrapper and one rule for old data. Some of these may be deliberate, so review each one.

### H5. Text contrast is too low · calculated from the colour tokens

Text this size needs 4.5:1. Control borders need 3:1.

| Pair | Dusk | Midnight | Light |
| --- | --- | --- | --- |
| White on main button gradient | 3.16–4.18 | 3.16–4.18 | 3.16–4.18 |
| White on danger button | 3.69 | 3.73 | 3.65 |
| White on danger button, hover | 2.65 | 2.65 | 4.93 |
| Muted text (`--text-3`), lowest to highest | 3.47–4.46 | 3.39–4.26 | 3.93–4.83 |
| Input border on page background | 1.75 | 1.63 | 1.52 |

- **Affected:** the tokens at the top of `styles.css`, and the `.btn.primary` and `.btn.danger` rules.
- **Recommendation:** adjust the token values. The look can stay close to today's.

### H6. The same action has different button styles · Count

- Cancel has 5 class combinations. Close is grey 12 times, primary up to 3 times and red once.
- Buttons that start with the same word also vary: Open 7, Copy 7, Create 6, Show 6, Back 5. Some of that is fair, such as a row button next to a dialog button.
- There are three "main action" colours: accent blue, the brand gradient and violet.
- `.btn.primary` is restyled in 4 places (`styles.css:202, 1699, 1794, 4001`) and `.btn.danger` in 3 (`:204, 1704, 6005`).
- **Recommendation:** use four roles (main, neutral, quiet, danger) and one fixed style per common action. See [Buttons](#buttons).

### H7. Fields and icon buttons without names · Count

- 98 text fields have no linked label. No `<label>` in the app uses `htmlFor`.
- 10 icon buttons have no name at all: `components/ConnectFlow.tsx:160`, `pages/github/pr/ChecksSecurity.tsx:226`, `pages/github/PrFixAssistant.tsx:205`, `pages/history/CommitFilesExplorer.tsx:384`, `pages/history/DiffTheater.tsx:275-294`. Another 89 rely only on a tooltip.
- **Recommendation:** a `Field` component that links label, hint and error, and an `IconButton` that requires a label.

---

## Medium

### M1. Dialog sizes are hidden in CSS · Code

`Modal` offers 3 widths (520, 760, 1100). Separate `.modal.wide:has(…)` rules then change them from a distance, which adds 640, 1040, 1240 and 1480, plus several fixed heights. So `size="wide"` can mean anything from 640 to 1480px.

- **Affected:** `styles.css:4258, 5358, 5382, 5468, 5551, 5682, 8030`. The rules at `:2392, 4316, 7774` do the same for screens that no longer exist.
- **Recommendation:** four named sizes, set only by the `size` prop. See [Dialogs](#dialogs).

### M2. Eight ways to confirm · Code

`ConfirmDialog`, `SecureActionDialog`, type-to-confirm, hold-to-confirm, a checkbox (`dialogs/BranchDialogs.tsx:676`), inline yes/no, the terminal's own box, and the native `window.confirm` (`pages/code/CodePage.tsx:107,318,403`).

- Clearing the history log (`pages/OperationHistoryPage.tsx:62`) deletes it for good but isn't styled as danger. Dropping a stash (`pages/workspace/RepoRail.tsx:239`) is.
- **Recommendation:** three levels: can be undone (no dialog, offer Undo), destructive (danger dialog), permanent on the server (type to confirm).

### M3. Dialogs close differently · Code

- Clicking outside does nothing in `Modal`, but acts in the expanded terminal, the terminal confirmation and `CompareStudio`.
- About half of the dialogs can be locked while busy. The new environment dialog in `RepoSecrets.tsx` has a busy state but no lock.
- Escape drops typed input without asking in the secret editor and the paste-key dialog.
- **Recommendation:** put the busy lock and an unsaved-input check in `Modal`.

### M4. Menus and popovers rebuilt each time · Count

There are about 18 menu styles, 27 separate "click outside" handlers and about 39 Escape checks. The menus at `pages/github/PrDetail.tsx:232` and `pages/github/pr/MergeStatusPanel.tsx:43` don't close on Escape.

- **Recommendation:** one `Popover` and one `Menu`, built on the existing `menuFit.ts`.

### M5. Tabs and segmented controls · Count

- There are ten segmented controls (`segmented`, `seg`, `ax-seg`, `bmx-seg`, `chg-seg`, `cdv-seg`, `cx-seg`, `dt-seg`, `mc-seg`, `hd-seg`) and at least four tab bars.
- No tab is linked to its panel, and `AccountCenter` tabs are plain `div`s.
- **Recommendation:** one `Tabs` for switching pages and one `Segmented` for switching views.

### M6. No spacing, radius, shadow or layer scale · Count

| Property | Different values | Note |
| --- | --- | --- |
| Padding | 351 | No spacing tokens |
| Gap | 35 | |
| Border radius | 41 | `--radius` used about 17 times in 1,317 |
| Box shadow | 219 | No elevation tokens |
| Fixed height | 60 | Controls are 22, 24, 26, 28, 30, 32 or 34px |
| z-index | 27 | From 0 to 2000 |
| Breakpoints | 13 | From 520 to 1150px |

- **Recommendation:** add small scales based on the values already used most. See [Tokens](#tokens).

### M7. Colours are tied to one theme · Count

- Dusk's accent, `rgba(91,140,255…)`, is typed in 121 times, so it also shows in Midnight and Light, which have different accents. Success green (62) and warning amber (70) have the same problem.
- Light needs 167 lines of overrides and Midnight needs 3.
- Only Light has a general focus ring for buttons (`styles.css:1775`). There are 50 `outline: none` rules.
- **Recommendation:** make tints from tokens with `color-mix`, which the file already uses, and add one focus ring for all themes.

### M8. Text sizes have names but no difference · Code

- `--fs-sm` to `--fs-2xl` are all 13px. In a test page, `h1` to `h4` and body text all measured 13px. A comment says the 13px limit is deliberate, so this is about naming and hierarchy, not a bug.
- **Side effect:** the text size buttons in the diff focus view (`pages/history/DiffTheater.tsx:176-177`) should only change between 12 and 13px.
- **Recommendation:** remove the duplicate names, use weight and colour for hierarchy, and give code text its own size setting.

### M9. Loading, empty and toast states vary · Count

- **Loading:** spinner (35), skeleton (24), hourglass (20), raw spinner classes (6), `Working` overlay (7), and about 50 different texts.
- **Empty:** about 30 class names.
- **Toasts:** they vanish after 5 seconds (10 with a button), don't pause on hover and have no close button (`state/AppState.tsx:116`).
- **Recommendation:** skeleton for first load, button spinner for actions, `Working` for long Git work, one `EmptyState`, and toasts that pause on hover.

### M10. The same feature built more than once · Code

I matched these by title and location. Compare each pair before merging them.

| Feature | Versions |
| --- | --- |
| Accounts | `components/AccountsHub.tsx`, Manage accounts (`App.tsx:56`) |
| Merge | `QuickMergeDialog`, `BranchMergeDialog`, `MergeDialog` |
| New worktree | `CommitActions.tsx:598`, `WorktreePanel.tsx:80` |
| New branch | `RepoRail.tsx:453`, `CreateBranchFromCommitDialog`, `PublishBranchDialog` |
| New SSH key | `SshKeysModal`, `SshKeyFields`, `KeysPage.tsx:700` |
| Log viewer | `RunDetail.tsx:279`, `ChecksSecurity.tsx:240` |
| File at a commit | `FileDiffList.tsx:106`, `CommitFilesExplorer.tsx:530` |

### M11. The shortcuts window is wrong · Code

| Keys | The window says | The code does |
| --- | --- | --- |
| Ctrl+1…9 | Switch repository tab | Switches page (`pages/RepoNav.tsx:166`) |
| Ctrl+B | Show / hide repositories sidebar | Opens the branch picker (`components/RepoSyncBar.tsx:148`) |
| Ctrl+Shift+F | Filter branches | No handler found |
| Ctrl+P, Ctrl+Tab, Ctrl+K, Ctrl+Shift+O | Not listed | They work |

- Ctrl+Shift+N is handled in two places (`RepoSyncBar.tsx:151`, `RepoRail.tsx:138`).
- J/K still move the list behind an open dialog (`GitHistoryPage.tsx:592-599`, `PrList.tsx:207`, `CreatePr.tsx:175`).
- **Recommendation:** one shortcut list that both the handlers and the window read, switched off while a dialog is open.

### M12. Lists and tables have no shared base · Count

There are 8 `<table>` elements, but only one screen uses the shared `table.list`. Pull requests, runs, commits and files each have their own row layout, hover and selected styles. I found no list virtualisation, and I did not measure speed with large repositories.

- **Recommendation:** a shared `ListRow` (icon, title, meta, actions, selected) and one `DataTable`.

### M13. Desktop window behaviour · Code

- **Window controls covered:** the expanded terminal and its confirmation cover the whole window, including the title bar (`styles.css:7133, 7168`). While they are open, you can't drag, minimise or close the window with its buttons. Other dialogs correctly start below the title bar.
- **Breakpoints that never apply:** the window can't be narrower than 900px (`src-tauri/tauri.conf.json`), so 20 of 41 width rules can't apply unless the page is zoomed.
- **Browser menu:** nothing turns off the web view's own right-click menu, so it should appear wherever the app has no menu of its own.
- **Tooltips:** more than 500 native `title` tooltips. They are slow to appear, unstyled and don't show on keyboard focus.
- **Headings:** only 7 `<h1>`, and several main screens have none.

---

## Low

| # | Problem | Where | Recommendation |
| --- | --- | --- | --- |
| L1 | 11 files the app never loads, about 2,500 lines | `InstallationTokenList`, `PushRulesPanel`, `Stepper`, `TransplantDialog`, `PickChanges`, `AccountSecurity`, `AccountsPage`, `UndoCommits`, `approvalGate`, `RoleCard`, `WorktreeSync` | Delete after you confirm none is planned work |
| L2 | About 950 of 3,500 CSS classes look unused; 450 selectors are declared twice; 166 `!important`. The undefined `--r` and `--guide` tokens are only in unused rules. | `styles.css` (8,045 lines) | Remove in small steps with screenshots |
| L3 | 3 relative-time functions with different wording; two print "1 hours ago". 3 file-size functions and many date formats. | `FileDiffList`, `github/common`, `format`, `AccountRepos.tsx:15`, `FileView.tsx:50`, `CommitActions.tsx:699` | One `format.ts` |
| L4 | About 7 avatar versions, 5 copies of one 8-colour palette and 4 copies of the branch-colour function | `Face`, `RepoTabStrip`, `RepoSwitcher`, `Select`, `AccountsHub`, `BranchPicker`, `graphStyle` | One `Avatar` and one `branchColor` |
| L5 | Mixed title casing ("Create Repository", "New environment"), ⋮ and ⋯, ✕ and ×, emoji and symbols as icons | All dialogs | One casing rule and one icon set |
| L6 | 285 inline styles in 86 files; `ResultCard` takes 4 props it never shows; 808 of 832 buttons have no `type` | Many | Clean up as files are touched |
| L7 | "Developer Tools" is in the View menu, but its handler exists only in debug builds. Ctrl+Shift+A is shown in the menu, and I found no key handler for it in the interface. | `src-tauri/src/host.rs`, `src-tauri/src/lib.rs:72` | Hide or enable the first; test the second on Windows |

---

## Proposed standard

These are starting values taken from what the app already uses, not a new design. Names can change.

### Dialogs

| Size | Width | Use |
| --- | --- | --- |
| `sm` | 520 | Confirmations, short forms |
| `md` | 760 | Normal forms |
| `lg` | 1100 | Lists with details |
| `full` | Window minus margin | Diffs, commit history |

Title at the top left, close at the top right. Footer on the right: Cancel, then the main action.

### Buttons

| Role | Use | Look |
| --- | --- | --- |
| Main | The one main action in a view | One colour, the same everywhere |
| Neutral | Cancel, Close, Back, secondary actions | Grey |
| Quiet | Row and toolbar actions | No background |
| Danger | Delete, discard, revoke, abort | Red |

Two heights: 32 for normal, 26 for compact.

### Tokens

| Group | Values |
| --- | --- |
| Spacing | 2, 4, 6, 8, 12, 16, 24 |
| Radius | 6 controls, 8 cards, 12 dialogs, round |
| Shadow | Menu, dialog, toast |
| Layers | Sticky, title bar, dialog, menu, toast |
| Tints | Accent, success, warning, danger at two strengths, made from the theme colour |

### Shared components to add

All can be built with what is in the project. No new dependency is needed.

| Component | Replaces | Fixes |
| --- | --- | --- |
| `Notice` | Snacks inside dialogs | C1 |
| `Button`, `IconButton` | Hand-written button classes | H6, H7 |
| `Popover`, `Menu` | About 18 menu styles | H2, H3, M4 |
| `Tabs`, `Segmented` | About 14 versions | H3, M5 |
| `Field` | Unlinked labels | H7 |
| `AsyncView`, `EmptyState` | About 30 empty states | H4, M9 |
| `ListRow`, `DataTable` | Separate row layouts | H3, M12 |
| `Avatar`, `format` | Copies | L3, L4 |

---

## Suggested order

Each phase can be reviewed and released alone.

| Phase | Work | Risk |
| --- | --- | --- |
| 1. Safety | C1, H1, H2, H4 | Low: few files, no visual redesign |
| 2. Tokens | H5, M6, M7, M8 | Medium: small visual changes everywhere |
| 3. Buttons and dialogs | H6, M1, M2, M3 | Medium: many files, simple edits |
| 4. Shared controls | H3, H7, M4, M5, M9, M12 | Medium: do one screen at a time |
| 5. Desktop and shortcuts | M11, M13, L7 | Low |
| 6. Clean-up | M10, L1–L6 | Low, but confirm unused files first |

## Already good, keep it

- `Modal` closes only the top dialog when they are stacked.
- `ErrorPanel` is used 61 times with one layout: message, reasons, actions, technical details.
- `Select` and `BranchPicker` have full keyboard support.
- `menuFit.ts` keeps menus inside the window.
- 35 rules respect the reduced-motion setting.
- Font tokens are used almost everywhere.

## Limits

- I did not run the full app, its tests, or a screen reader. Only `ConfirmDialog`, `Snack`, `Modal`, `Pill` and heading sizes were tested live, in a browser instead of the Tauri window.
- Unused files were found by following every import from `main.tsx`. Unused CSS was found by searching for class names, so names built in code can be missed.
- **Correction to `ui-inventory.html`:** its totals of 79 dialogs and 893 buttons include the 11 unused files. Without them, there are 73 dialogs and 832 buttons. Its 13 dialog sizes also include an unused one, the 1320px transplant dialog.
