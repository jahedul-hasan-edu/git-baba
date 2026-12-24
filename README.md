# Git Baba

A security-first desktop Git client: review, authenticate and confirm every commit, push and pull.

## Setup & configure

Requirements:

- **Node.js 22.12+**
- **Git 2.30+** on your `PATH`
- **Rust (stable)** and the [Tauri prerequisites](https://v2.tauri.app/start/prerequisites/), only for the `tauri:*` commands

```bash
git clone https://github.com/jahedul-hasan-edu/git-baba.git
cd git-baba
npm install
```

There are no config files to edit. In the app, open a repository and go to **Settings → Security & Access → Sign in as**, then choose how it signs in:

- **Account:** the account you signed in with
- **SSH:** one of your SSH keys
- **GitHub App:** an App ID and its `.pem` private key. The App needs **Contents** and **Pull requests** set to *Read and write*.

App data is stored in `%APPDATA%\Git Baba` (Windows), `~/Library/Application Support/Git Baba` (macOS) or `~/.config/Git Baba` (Linux). To use another folder in development, set `GG_USER_DATA_DIR`.

## Run

| Command | What it does |
| --- | --- |
| `npm run dev` | Electron app in development mode |
| `npm run tauri:dev` | Tauri app in development mode |
| `npm start` | Production build, then launch in Electron |
| `npm test` | Run the tests |
| `npm run typecheck` | Check the TypeScript types |
| `npm run tauri:build` | Build the Tauri app and installers |
| `npm run tauri:portable` | Build the single-file Windows `.exe` (needs NSIS) |

## Releases

Download the latest version from [Releases](https://github.com/jahedul-hasan-edu/git-baba/releases/latest):

| Platform | File |
| --- | --- |
| Windows installer | `GitBaba-Setup-<version>.exe` or `.msi` |
| Windows portable | `GitBaba-Portable-<version>.exe` |
| macOS (Apple Silicon) | `GitBaba-<version>-mac-arm64.dmg` |
| macOS (Intel) | `GitBaba-<version>-mac-x64.dmg` |

Builds are not code-signed yet. On Windows, choose **More info → Run anyway**. On macOS, run `xattr -dr com.apple.quarantine "/Applications/Git Baba.app"`.

Every push to `main` publishes a new patch release through [`release.yml`](.github/workflows/release.yml). For a minor or major version, run that workflow manually on `main` and choose the bump.

## Tech stack

- **Desktop:** Tauri 2 (Rust) for releases, Electron 44
- **UI:** React 19, TypeScript, Vite
- **Terminal:** xterm.js
- **Tests:** Vitest
- **CI/CD:** GitHub Actions
