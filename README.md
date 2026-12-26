# Git Baba

A desktop Git client for everyday work: check and commit, push in one click, scan a pull before it lands, and undo conflict choices. Built with Tauri, Rust and React.

[Download](#download) · [Setup](#setup) · [Configuration](#configuration) · [Release](#release)

## Download

Get the latest version from **[Releases](https://github.com/jahedul-hasan-edu/git-baba/releases/latest)**.

| Platform | File |
| --- | --- |
| Windows 10+ installer | `GitBaba-Setup-<version>.exe` or `GitBaba-Setup-<version>.msi` |
| Windows 10+ portable | `GitBaba-Portable-<version>.exe` |
| macOS, Apple Silicon | `GitBaba-<version>-mac-arm64.dmg` |
| macOS, Intel | `GitBaba-<version>-mac-x64.dmg` |

You need [Git](https://git-scm.com/downloads) 2.30 or newer.

The builds are not code-signed yet:

- **Windows:** if SmartScreen appears, choose **More info → Run anyway**. The portable file needs Microsoft Edge WebView2, which Windows 11 already has.
- **macOS:** run `xattr -dr com.apple.quarantine "/Applications/Git Baba.app"` once after copying the app.

Coming from version 4 or older? Versions restarted at 1.0.0, so the app does not offer this update. Install it by hand.

## Setup

To build the app yourself you need:

- Node.js 22+
- Rust (stable)
- The [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/) for your system

```bash
npm ci
npm run dev       # run the app
npm run build     # make the installers, in src-tauri/target/release/bundle
npm run portable  # make the single-file Windows .exe, in release (needs NSIS)
```

Checks:

```bash
npm run typecheck
npm run check:ui  # the UI rules (UI_CONSTITUTION.md); every build runs them too
npm test
npm run gate    # Rust formatting, lint and tests
```

## Configuration

Everything is set inside the app. Its data lives in:

| System | Folder |
| --- | --- |
| Windows | `%APPDATA%\Git Baba` |
| macOS | `~/Library/Application Support/Git Baba` |
| Linux | `~/.config/Git Baba` |

To use another folder in development, set `GG_USER_DATA_DIR`.

Saved sign-ins are encrypted, with the key kept in the system keychain. Nothing is saved unless you choose to.

**Accounts:** File → Accounts connects GitHub, GitLab, Bitbucket, Azure DevOps and Gitea.

**Each repository** (its Settings tab):

- **Sign in as:** your account, an SSH key or a GitHub App. Opening a repository chooses an SSH key of this computer that works for it, or else your account. A GitHub App is only used when you set it.
- **Run repository Git hooks:** off by default.
- **Allow saving credentials:** off by default. Turning it off deletes the saved ones.
- **GitHub Enterprise API URL:** for example `https://ghe.example.com/api/v3`.

**GitHub App** (optional, for short-lived tokens limited to one repository):

1. Create an App in GitHub → Settings → Developer settings → GitHub Apps, with the webhook off.
2. Give it **Contents: Read and write** and **Pull requests: Read and write**. To push changes to `.github/workflows`, also **Workflows: Read and write**.
3. Generate a private key and install the App on your repositories.
4. In Git Baba, open the repository's **Settings → Security & access** and enter the App ID and key.

## Release

Merging into `main` publishes a release. The [release workflow](.github/workflows/release.yml) builds the Windows files, tags the version and publishes it. The Mac files are added to the same release when their build finishes.

- **Version:** the first release is 1.0.0, then each merge adds a patch.
- **Minor or major version:** run the workflow by hand on `main` and choose the bump.
- **Pull requests into `main`:** only build, as a check.
