# Launch test plan

For the next release of Git Baba (1.1.2 or later). Not v1.1.1: see B1.

- **P0** must pass, or the launch stops. **P1** must pass, or be listed as a known issue. **P2** can wait.
- Test the **files from the release**, not `npm run dev`. The release build is stricter: any crash in the backend closes the whole app, and the page's security rules are tighter.
- Write the version, the system and the date next to each run. Put a ticket number where something fails.

[Blockers](#1-blockers) · [Automated](#2-automated-checks) · [Setup](#3-setup) · [Manual tests](#4-manual-tests) · [Release and website](#5-release-files-website-and-update) · [Go / no-go](#6-go--no-go) · [After launch](#7-after-launch)

## 1. Blockers

B1 to B5 and B7 are fixed in 1.1.2. They passed in the built app (Windows, 31 December 2026). B8 and B11 are fixed in the code but not released. B6, B9, B10, B12 and B13 are open.

| | What | Where | Seen by |
| --- | --- | --- | --- |
| **B1** (fixed) | v1.1.1 closes as it opens. Its first web request (the update check) runs before the app is ready for secure connections. It is the "Latest" release, so the README and the website hand it out. | `src-tauri/src/ported/shell.rs`, `src-tauri/src/github/client.rs` | Test on the v1.1.1 code: the update check crashes, and a crash closes the release build |
| **B2** (fixed) | Discard deletes a file even when its backup copy could not be made. | `src-tauri/src/git/staging.rs`, `discard` | Test on the v1.1.1 code: the file was gone, with 0 backups, and the app said it worked |
| **B3** (fixed) | Editing a file that is not UTF-8 (for example Windows-1252) and saving it replaces its accented letters with `�`, on every line. | `src-tauri/src/ported/github_actions.rs`, `read_local_file` | Test on the v1.1.1 code: `café naïve` was saved as `caf� na�ve` |
| **B4** (fixed) | Closing the window with unsaved file edits loses them without a question. Edits live in memory only, and nothing listens for the close. | `src/renderer/pages/code/drafts.ts` | Reading the code |
| **B5** (fixed) | Deleting a file that was never committed cannot be undone, but the dialog says it can be restored from the Changes tab. | `src/renderer/pages/code/CodePage.tsx`, `src-tauri/src/ported/shell.rs` | Test on the v1.1.1 code: the file was gone, and Changes was empty |
| **B6** | The release never runs the backend tests: `npm run gate` is not in the workflow. | `.github/workflows/release.yml` | Reading the workflow |
| **B7** (fixed) | Resolving a conflict in a file that is not UTF-8 replaces its accented letters with `�`, as B3 did. | `src-tauri/src/git/conflicts.rs`, `conflict_file` and `write_resolution` | Test on the v1.1.1 code: `café` was saved as `caf�` |
| **B8** (fixed) | Saving a file in the Code tab writes over a change made to it in another program meanwhile, without a word. | `src-tauri/src/ported/shell.rs`, `write_file` | D11 in the built app |
| **B9** | The header hides the branch name: "not published" leaves one letter of it, and commits to push and to pull leave "m..". | `src/renderer/components/RepoSyncBar.tsx`, `--pick-w` in `src/renderer/styles.css` | Looking at the built app, at 1280 × 820 and 900 × 600 |
| **B10** | In the smallest window (900 × 600) with the sidebar opened, the Actions list is squashed: run names are cut to a letter, the progress bar lies over the text, and Newer and Older are out of sight. | `.acx-row`, `.acx-prog` and `.acx-foot` in `src/renderer/styles.css` | Looking at the built app |
| **B11** (fixed) | Saving a resolved conflict writes over a change made to the file in another program meanwhile, as B8 did. Also when that program resolved it and the page had shown so. | `src-tauri/src/ported/conflicts.rs`, `write` and `take_side`; `ConflictsPage.tsx`, `confirm` | E10 in the built app |
| **B12** | A conflict resolved in another editor can't be kept from the Conflicts page: it offers only Current or Incoming. It has to be staged outside the app. | `ConflictsPage.tsx`, `blocksOf` | E10 in the built app |
| **B13** | Accept incoming / Accept current (⋮ in the Changes panel) replaces every conflicted file without asking, also one resolved in another program. Restore conflict brings that text back. | `src-tauri/src/ported/conflicts.rs`, `take_side_all` | E10 in the built app |

## 2. Automated checks

Run on the exact commit that will be released. All must pass.

| | Command | Covers | In the release build? |
| --- | --- | --- | --- |
| A1 | `npm run typecheck` | Types | Yes |
| A2 | `npm run check:ui` | The UI rules | Yes |
| A3 | `npm test` | Unit tests, and every story with its interaction and accessibility checks | Yes, on Windows and both Macs |
| A4 | `npm run gate` | Rust formatting, lint, recorded backend answers, sign-in, create and clone against a local server | **No** (B6). Run it by hand on Windows **and** on a Mac |
| A5 | `npm audit --omit=dev`, and `cargo audit` in `src-tauri` | Known holes in dependencies | **No** |

Run one story run at a time: parallel runs give false time-outs.

**What no automated check covers**, so section 4 has to:

- The real window: the stories use a pretend backend, the backend tests have no window.
- 95 of the 313 backend commands have no recorded case or flow test. Among them: the terminal, removing or moving a repository, saving and deleting files, account sign-in and sign-out, GitHub Apps and their tokens, cherry-picking parts of a branch, and the clipboard.
- Real GitHub, GitLab, Bitbucket, Azure DevOps and Gitea servers.
- Installing, updating and uninstalling.

### Unit and integration tests to write

What exists: 94 unit tests for the interface, 72 for the backend, and three backend integration tests (recorded answers, sign-in, create and clone). New backend tests go in `src-tauri/tests`, like `repo_flows.rs`: the recorded answers came from the old app, and there is no way to record more.

**Unit: one function at a time**

| | Test | Where | |
| --- | --- | --- | --- |
| T1 | Conflicts: accept current, incoming, both. With CRLF, no last line break, and a marker left half open | `src/shared/conflicts.ts` | P0 |
| T2 | A damaged `repositories.json` or `accounts.json`: the app starts, and the damaged file is kept. Today it reads as an empty list, and the next change writes that over it | `src-tauri/src/stores/repos.rs`, `ported/accounts.rs` | P0 |
| T3 | A saved sign-in that is cut short or empty: signed out, no crash. The wrong key is tested already | `src-tauri/src/secrets.rs` | P2 |
| T4 | Which version is newer: 1.10.0 after 1.9.0, and the same version is not an update | `src-tauri/src/ported/shell.rs`, `check_update` | P1 |
| T5 | Every command that changes a repository waits its turn. `git:setRemote`, `git:removeRemote` and `git:worktreePrune` do not today | `src-tauri/src/locks.rs` | P1 |
| T6 | The interface and the backend list the same commands. They do today (313), but nothing checks it | `src/shared/api.ts`, `src-tauri/src/ported/mod.rs` | P1 |
| T7 | Can this pull request be merged: one case for each reason it cannot | `src/renderer/pages/github/pr/mergeVerdict.ts` | P1 |
| T8 | Pull request search, token types, and opening, closing and moving tabs | `src/shared/prQuery.ts`, `tokenKind.ts`, `src/renderer/services/repoTabs.ts` | P2 |

**Integration: real commands, real Git, local servers**

| | Test | Guards | |
| --- | --- | --- | --- |
| T9 | The update check, and a web image, as the app's very first request | B1 | P0 |
| T10 | **Written:** `src-tauri/tests/file_safety.rs`. Discard without a possible backup, edit a Windows-1252 file, save over a change made in another program, resolve a conflict in one, resolve a conflict another program changed, delete a new file | B2, B3, B5, B7, B8, B11 | P0 |
| T11 | Remove a repository: the folder stays, also when the Recycle Bin / Trash refuses it. Move and duplicate one | D9 | P0 |
| T12 | Account: add, sign in, sign out, forget. Afterwards no token is left in the data folder | S1, S7, S8 | P0 |
| T13 | GitHub App: make a token, use it, revoke it, let it expire | S5 | P1 |
| T14 | Bring over a branch's own commits, and only some lines of them, with and without a conflict | D7 | P1 |
| T15 | Terminal: start, type, resize, end. No process is left. Needs a way to read its output without a window | F4 | P1 |
| T16 | Git was killed and left `index.lock` behind: a clear error, nothing lost | D10 | P1 |
| T17 | `repo_flows` and `sign_in` with Git 2.30 | E11 | P1 |
| T18 | The recorded backend answers fit the types in `api.ts`. The stories use pretend answers, so a mismatch shows up nowhere | – | P1 |

**The built app**

| | Test | Guards | |
| --- | --- | --- | --- |
| T19 | In the release workflow, after the build: start the app on Windows and Mac, and stop the release if it is not still open after a minute. This would have stopped v1.1.1 | B1, I1 | P0 |
| T20 | Drive the app's window on Windows: open a repository, stage, commit, push to a local remote, and close with an unsaved edit | B4, E1–E5 | P1 |

A test for a bug must fail before the fix and pass after it.

## 3. Setup

**Computers**

| | System | Why |
| --- | --- | --- |
| W1 | Windows 11, clean user, no developer tools, Git only | What a new user has |
| W2 | Windows 10 without WebView2 | The portable file needs it |
| W3 | Windows 11 with 1.0.2 or 1.1.0 installed and in use | Updating keeps everything |
| M1 | Mac, Apple Silicon | |
| M2 | Mac, Intel | A build of its own |

Use Git 2.30 (the oldest one supported) on one of them, and the newest on the others.

**Accounts:** use test accounts, never your own. Two on GitHub (one owns the repositories, one is a collaborator with read access), and one each on GitLab, Bitbucket, Azure DevOps and Gitea. One GitHub App. SSH keys with and without a passphrase.

**Repositories:** make them for the test, and keep a copy to start again from.

| | Contents |
| --- | --- |
| R1 | Small and ordinary, with a remote |
| R2 | Empty, no commits |
| R3 | Two branches that conflict: text, a binary file, and a file deleted on one side |
| R4 | Large: 50,000+ commits, 10,000+ files, one file over 100 MB |
| R5 | Awkward names: spaces, `é`, `日本語`, emoji, `a & b`, a path over 260 characters. CRLF, UTF-16 and Windows-1252 files |
| R6 | Submodule, Git LFS, several worktrees, stashes |
| R7 | Hostile: hooks, `core.fsmonitor` and an external diff that each write a file when they run |
| R8 | Protected `main`, a required review, a required check, and a secret in an unpushed commit |

## 4. Manual tests

### Install and first start: P0

| | Do | Must happen | Win | Mac |
| --- | --- | --- | --- | --- |
| I1 | Install each file (`.exe`, `.msi`, `.dmg`) on a clean computer and open the app | It opens and stays open for 5 minutes | ☐ | ☐ |
| I2 | Open it with no account and no repository | Welcome page, no error | ☐ | ☐ |
| I3 | Open it with no internet connection | Opens. Local work is possible, and network errors are clear | ☐ | ☐ |
| I4 | Open it without Git installed | Says Git is missing and where to get it. Works after installing Git and restarting | ☐ | ☐ |
| I5 | Portable file on W1 and on W2 | W1: opens. W2: a clear message about WebView2, not silence | ☐ | – |
| I6 | Follow the README for SmartScreen and for `xattr` word for word | The steps are right | ☐ | ☐ |
| I7 | Install over the older version on W3 | Repositories, accounts, settings and theme are all still there | ☐ | ☐ |
| I8 | Start the app twice, and add a repository in each | Neither list loses a repository | ☐ | ☐ |
| I9 | Uninstall | The app is gone and the repositories are untouched | ☐ | ☐ |

### Everyday work: P0

After each step, compare with `git status` and `git log` in a terminal.

| | Do | Must happen | Win | Mac |
| --- | --- | --- | --- | --- |
| E1 | Open, create and clone a repository (HTTPS and SSH). Cancel a clone of R4 halfway | Right branch and remote. Cancelling stops the download and offers to remove the leftover | ☐ | ☐ |
| E2 | Stage a file, one hunk and one line. Unstage each. Repeat with R5 | Exactly that part is staged | ☐ | ☐ |
| E3 | Commit, amend, and commit with a multi-line message | Author, message and files are right | ☐ | ☐ |
| E4 | Signed commit with SSH, then GPG | GitHub shows "Verified" | ☐ | ☐ |
| E5 | Push R1. Push a new branch. Push when the remote is ahead | The first two arrive. The last is refused, nothing is overwritten, and pulling is offered | ☐ | ☐ |
| E6 | Push to R8's protected branch, and push its secret | Refused, naming the rule, the file and the commit. The fix works and its undo restores the commits | ☐ | ☐ |
| E7 | Pull with each strategy: fast-forward, merge, rebase | The review comes first, and cancelling changes nothing | ☐ | ☐ |
| E8 | Pull a commit with a suspicious script in it | The scan flags it before it reaches the folder | ☐ | ☐ |
| E9 | Create, rename, switch, merge and delete branches. Switch with uncommitted changes: carry, stash, stash and apply | Changes end up where the dialog said | ☐ | ☐ |
| E10 | Resolve R3: accept current, incoming, both, edit by hand, undo a choice, then continue. Repeat and abort. Repeat while another editor changes the files | Undo restores the conflict. Abort puts everything back. It asks before it writes over the other editor's text, and keeps a copy | ☐ | ☐ |
| E11 | E9 and E10 with Git 2.30 | Works, or says the forecast is not available. No wrong forecast | ☐ | ☐ |

### Nothing gets lost: P0

| | Do | Must happen | Win | Mac |
| --- | --- | --- | --- | --- |
| D1 | Discard a changed file, a new file, and one hunk | A copy is in `discard-backups` in the app's data folder | ☐ | ☐ |
| D2 | Discard while that folder cannot be written (B2) | Stops, and the file stays | ☐ | ☐ |
| D3 | Edit and save files in Windows-1252, UTF-16, UTF-8 with BOM and CRLF (B3) | Windows-1252 and UTF-16: editing is refused. The others: only your line changes in `git diff` | ☐ | ☐ |
| D4 | Close, Exit and Restart with an unsaved file edit (B4) | Asks first | ☐ | ☐ |
| D5 | Close the app while a command runs in the terminal | Asks first, or the command ends cleanly | ☐ | ☐ |
| D6 | Reset (soft, mixed, hard) with uncommitted changes, then undo | Commits and changes are back | ☐ | ☐ |
| D7 | Rebase, cherry-pick and revert, with and without conflicts | The result matches Git's own. Stopping leaves nothing half done | ☐ | ☐ |
| D8 | Drop a stash. Delete an unmerged branch. Delete a new file, an ignored one and a changed one in the Code tab (B5) | The dialog says what is lost for good. For the files: a copy is in `discard-backups`, and the dialog closes | ☐ | ☐ |
| D9 | Remove a repository, with and without its folder | The folder stays, or goes to the Recycle Bin / Trash | ☐ | ☐ |
| D10 | Kill the app during a commit, a pull and a clone. Open it again | It opens, the repository is usable, and an unfinished merge is shown | ☐ | ☐ |
| D11 | Change files in another editor while the app is open | The app shows the new state. Saving an edit of that file asks before it writes over it, and keeps a copy | ☐ | ☐ |
| D12 | Fill the disk, then commit and save settings | A clear error. The repository list survives | ☐ | ☐ |
| D13 | Merge two branches that changed the same line of a Windows-1252 file (B7). Keep Current, then repeat and keep Incoming | No block choices and no Edit manually. The file is byte for byte the side you kept | ☐ | ☐ |

### Sign-in and secrets: P0

| | Do | Must happen | Win | Mac |
| --- | --- | --- | --- | --- |
| S1 | Sign in to GitHub: in the browser, with a token, and from the GitHub CLI. Cancel each once | Works, and cancelling leaves nothing behind | ☐ | ☐ |
| S2 | Connect GitLab, Bitbucket, Azure DevOps and Gitea, then clone, pull and push on each | Works | ☐ | ☐ |
| S3 | Two GitHub accounts, one repository each. Push from both | Each push uses its own account | ☐ | ☐ |
| S4 | Open a repository whose SSH key works. Then one from an unknown server | The key is chosen. The unknown server is offered no key | ☐ | ☐ |
| S5 | GitHub App: add the key, push, then look at the token list | The push shows the App, and the token is revoked afterwards | ☐ | ☐ |
| S6 | Revoke the token on GitHub, then push | Asks to sign in again, without a loop | ☐ | ☐ |
| S7 | Search the app's data folder, the log, copied error details and `git config` for the test token | Not found in plain text | ☐ | ☐ |
| S8 | Turn off "Allow saving credentials", and sign out | The saved ones are deleted | ☐ | ☐ |
| S9 | Deny access to the system keychain | The app works and saves nothing | ☐ | ☐ |
| S10 | Open R7 and click through every tab: status, diff, commit, pull | None of its programs run. Hooks run only after turning them on | ☐ | ☐ |
| S11 | Open a README with a script, a `javascript:` link and a `file:` link | Nothing runs and nothing opens | ☐ | ☐ |

### GitHub: P1

| | Do | Must happen | Win | Mac |
| --- | --- | --- | --- | --- |
| G1 | Open a pull request, review, comment, reply, resolve, approve and merge each way | The website shows the same | ☐ | ☐ |
| G2 | Merge while a check fails, a review is missing, or there is a conflict | Blocked, with the real reason | ☐ | ☐ |
| G3 | Actions: read a log, re-run, cancel, start a workflow by hand | The website shows the same | ☐ | ☐ |
| G4 | Settings: secrets, deploy keys. Delete a repository made for this test | Works, and deleting asks for the name | ☐ | ☐ |
| G5 | All of these as the read-only collaborator | Actions that need more access are off or explained | ☐ | ☐ |
| G6 | Use up the API limit, or block `api.github.com` | A clear message. Local Git still works | ☐ | ☐ |
| G7 | Push from the second account | One notification within about a minute, and none for your own push | ☐ | ☐ |

### Other features: P1

| | Do | Must happen | Win | Mac |
| --- | --- | --- | --- | --- |
| F1 | History: graph, search, filter, compare, blame, tag, save a patch | Matches `git log --graph` | ☐ | ☐ |
| F2 | Worktrees: add, open, sync, lock, remove. Delete a folder by hand, then restore it | The app offers to restore it | ☐ | ☐ |
| F3 | Code tab: search, edit, find and replace, undo. Open an image, a PDF and a binary file | Right viewer for each | ☐ | ☐ |
| F4 | Terminal: every shell in the list, split, resize, colours, paste, `Ctrl+C`, a folder named `a & b` | Works like the system's own terminal | ☐ | ☐ |
| F5 | Terminal as administrator: say yes, then no | Opens in the repository's folder, and "no" is not an error | ☐ | – |
| F6 | R6: submodule, LFS and stashes | Shown correctly, and LFS files are not damaged | ☐ | ☐ |

### Look, keys and speed: P1

| | Do | Must happen | Win | Mac |
| --- | --- | --- | --- | --- |
| U1 | Every page in Auto, Light, Dusk and Midnight | Readable, nothing cut off | ☐ | ☐ |
| U2 | The smallest window (900 × 600), full screen, 125 / 150 / 200% scaling, and a second screen with another scale | Nothing overlaps, and the window buttons work | ☐ | ☐ |
| U3 | Move, snap, minimise and maximise the window. On a Mac, use the menu bar | Behaves like other apps | ☐ | ☐ |
| U4 | Open, stage, commit and push with the keyboard only. Try every shortcut in the list (`Ctrl+/`) | Focus is always visible, and Mac shortcuts use ⌘ | ☐ | ☐ |
| U5 | The same with Narrator / VoiceOver | Every button has a name | ☐ | ☐ |
| U6 | R4: open, scroll the history, stage 10,000 files, open the biggest diff | The window never freezes, and long work shows progress | ☐ | ☐ |
| U7 | Leave it open for 8 hours with 10 repositories, and put the computer to sleep once | Memory stays level, and it works after waking | ☐ | ☐ |

## 5. Release files, website and update

| | Do | Must happen | |
| --- | --- | --- | --- |
| R-1 | Look at the release on GitHub | 5 app files and `SHA256SUMS.txt`, and every checksum matches | ☐ |
| R-2 | Look at the version in the file name, the footer, About and the installer | The same everywhere | ☐ |
| R-3 | Scan the Windows files with Defender and VirusTotal | No unexpected warnings | ☐ |
| R-4 | Click every download on the website, from Windows and from a Mac | Gets the newest version | ☐ |
| R-5 | Load the website with `api.github.com` blocked | Its fallback links work (they point to 1.0.1) | ☐ |
| R-6 | Open 1.1.0, signed in, and use Help → Check for Updates. Then again signed out | Signed in: offers the new version, and its page opens. Signed out: 1.0.1 to 1.1.0 may close here, as in B1. They cannot be fixed any more, so say so in the release notes | ☐ |
| R-7 | Check for updates on a Mac before the Mac files are there | Not offered yet | ☐ |
| R-8 | Follow the README from top to bottom on a clean computer | Every step is right | ☐ |

## 6. Go / no-go

Launch when all of these are true:

- [ ] B1 to B13 are fixed, or accepted in writing
- [ ] A1 to A5 pass on the release commit
- [ ] T1, T2, T9 to T12 and T19 are written, pass, and run in the release workflow
- [ ] Every P0 passes on W1, W3, M1 and M2, with the release files
- [ ] Every failed P1 is in the release notes as a known issue
- [ ] v1.1.1 is no longer the "Latest" release
- [ ] Someone who did not build the app has done I1, E1, E3 and E5 alone

## 7. After launch

- **First hour:** download each file from the website, and do I1, E3 and E5 again.
- **First week:** read new issues every day.
- **Going back:** merging into `main` publishes at once, and the app cannot update itself. To stop a bad release, mark the last good one as "Latest" on GitHub. The website and the update check both follow that. Then release the fix.
