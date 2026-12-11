import { app, BrowserWindow, clipboard, dialog, ipcMain, Menu, Notification, safeStorage, session, shell, type IpcMainInvokeEvent } from 'electron';
import { setHost } from './host';
import { startBackend } from './bootstrap';
import * as fs from 'node:fs';
import * as path from 'node:path';

/**
 * The app was renamed from "Git Guardian" to "Git Baba", which changes the data folder.
 * On first launch, copy the app's own files (repository list, history, accounts and the
 * opt-in encrypted credentials) from the old folder. The old folder is left untouched.
 */
function migrateLegacyData(userData: string): void {
  const legacy = path.join(app.getPath('appData'), 'Git Guardian');
  if (path.resolve(legacy) === path.resolve(userData)) return;
  if (fs.existsSync(path.join(userData, 'repositories.json')) || !fs.existsSync(path.join(legacy, 'repositories.json'))) return;
  try {
    fs.mkdirSync(userData, { recursive: true });
    for (const name of ['repositories.json', 'history.json', 'accounts.json']) {
      const src = path.join(legacy, name);
      if (fs.existsSync(src)) fs.copyFileSync(src, path.join(userData, name));
    }
    const secrets = path.join(legacy, 'secrets');
    if (fs.existsSync(secrets)) fs.cpSync(secrets, path.join(userData, 'secrets'), { recursive: true });
  } catch {
    // Migration is best-effort; the app works with an empty profile.
  }
}
import { fileURLToPath } from 'node:url';
import { AppContext } from './context';
import type { AppMenuId } from '../shared/api';
import { registerIpc } from './ipc/register';
import { disposeTerminals } from './ipc/terminalHandlers';
import { desktopText } from './notifications/desktop';
import type { AppNotification } from '../shared/types';
import { type Encryptor } from './repositories/SecretStore';

setHost({
  clipboard: { readText: () => clipboard.readText(), writeText: (t) => clipboard.writeText(t), clear: () => clipboard.clear() },
  dialog: {
    showOpenDialog: (win, opts) => (win ? dialog.showOpenDialog(win as BrowserWindow, opts as Electron.OpenDialogOptions) : dialog.showOpenDialog(opts as Electron.OpenDialogOptions)),
    showSaveDialog: (win, opts) => (win ? dialog.showSaveDialog(win as BrowserWindow, opts) : dialog.showSaveDialog(opts)),
  },
  shell: {
    openExternal: (u) => shell.openExternal(u),
    openPath: (p) => shell.openPath(p),
    showItemInFolder: (p) => shell.showItemInFolder(p),
    trashItem: (p) => shell.trashItem(p),
  },
  app: { quit: () => app.quit() },
});

const isDev = !app.isPackaged && process.argv.includes('--dev');
const DEV_URL = 'http://127.0.0.1:5173';
const RENDERER_FILE = path.join(__dirname, '..', '..', 'renderer', 'index.html');

let mainWindow: BrowserWindow | null = null;
let ctx: AppContext | null = null;

// Electron's safeStorage uses DPAPI (Windows), Keychain (macOS) or libsecret/kwallet (Linux).
// On Linux without a keyring it falls back to a hard-coded key; we refuse to store secrets then.
const electronEncryptor: Encryptor = {
  isAvailable() {
    if (!safeStorage.isEncryptionAvailable()) return false;
    if (process.platform === 'linux' && safeStorage.getSelectedStorageBackend?.() === 'basic_text') return false;
    return true;
  },
  encrypt: (plain) => safeStorage.encryptString(plain),
  decrypt: (data) => safeStorage.decryptString(data),
};

// Windows and macOS file systems are case-insensitive, and Chromium canonicalises file URLs
// (e.g. "c:\workspace" becomes "file:///C:/Workspace"), so compare paths case-insensitively there.
function normalizePath(p: string): string {
  const resolved = path.resolve(p);
  return process.platform === 'win32' || process.platform === 'darwin' ? resolved.toLowerCase() : resolved;
}

function isAppUrl(url: string): boolean {
  try {
    const u = new URL(url);
    if (isDev) return u.origin === new URL(DEV_URL).origin;
    return u.protocol === 'file:' && normalizePath(fileURLToPath(u)) === normalizePath(RENDERER_FILE);
  } catch {
    return false;
  }
}

function isTrustedSender(event: IpcMainInvokeEvent): boolean {
  const frame = event.senderFrame;
  if (!frame || !mainWindow || event.sender !== mainWindow.webContents) return false;
  // Only the top-level app document; never iframes.
  if (frame.parent) return false;
  return isAppUrl(frame.url);
}

const TITLE_BAR_HEIGHT = 34;

function createWindow(): void {
  mainWindow = new BrowserWindow({
    width: 1400,
    height: 900,
    minWidth: 1000,
    minHeight: 640,
    title: 'Git Baba',
    // The packaged app takes its icon from the executable; in development the window uses build/icon.png.
    ...(fs.existsSync(path.join(__dirname, '..', '..', 'build', 'icon.png')) ? { icon: path.join(__dirname, '..', '..', 'build', 'icon.png') } : {}),
    backgroundColor: '#0f1115',
    // The app draws its own title bar (icon, name, File / Help menus); the OS keeps the window buttons.
    ...(process.platform === 'darwin'
      ? { titleBarStyle: 'hiddenInset' as const }
      : { titleBarStyle: 'hidden' as const, titleBarOverlay: { color: '#0b0d10', symbolColor: '#a8afc0', height: TITLE_BAR_HEIGHT } }),
    show: false,
    webPreferences: {
      preload: path.join(__dirname, '..', 'preload', 'preload.js'),
      contextIsolation: true,
      nodeIntegration: false,
      nodeIntegrationInWorker: false,
      nodeIntegrationInSubFrames: false,
      sandbox: true,
      webSecurity: true,
      allowRunningInsecureContent: false,
      webviewTag: false,
      spellcheck: false,
      // DevTools are disabled in packaged builds.
      devTools: !app.isPackaged,
    },
  });

  mainWindow.once('ready-to-show', () => mainWindow?.show());

  // No navigation away from the app and no new windows; external links go through shell:openExternal.
  mainWindow.webContents.on('will-navigate', (e, url) => {
    if (!isAppUrl(url)) e.preventDefault();
  });
  mainWindow.webContents.on('will-redirect', (e, url) => {
    if (!isAppUrl(url)) e.preventDefault();
  });
  mainWindow.webContents.setWindowOpenHandler(({ url }) => {
    try {
      const u = new URL(url);
      if (u.protocol === 'https:' && (u.hostname === 'github.com' || u.hostname === 'docs.github.com' || u.hostname === 'git-scm.com')) {
        void shell.openExternal(u.toString());
      }
    } catch {
      // ignore malformed URLs
    }
    return { action: 'deny' };
  });
  mainWindow.webContents.on('will-attach-webview', (e) => e.preventDefault());

  if (isDev) void mainWindow.loadURL(DEV_URL);
  else void mainWindow.loadFile(RENDERER_FILE);

  mainWindow.on('closed', () => {
    mainWindow = null;
  });
}

// Development/testing only: isolate app data (repositories, history) in another folder.
if (!app.isPackaged && process.env.GG_USER_DATA_DIR) {
  app.setPath('userData', path.resolve(process.env.GG_USER_DATA_DIR));
}

app.enableSandbox();

// Windows shows toast notifications only for an app with an AppUserModelID (matches build.appId).
if (process.platform === 'win32') app.setAppUserModelId(app.isPackaged ? 'dev.gitbaba.app' : process.execPath);

/** Brings the window forward and opens the notification panel. */
function openNotifications(): void {
  if (!mainWindow) createWindow();
  if (mainWindow?.isMinimized()) mainWindow.restore();
  mainWindow?.show();
  mainWindow?.focus();
  mainWindow?.webContents.send('gg:notify', { type: 'open' });
}

// Keep a reference while shown: a garbage-collected Notification loses its click handler.
const shownNotifications = new Set<Notification>();

function showDesktop(items: AppNotification[]): void {
  if (!Notification.isSupported() || items.length === 0) return;
  // While the app is in front, the bell animates instead of interrupting with a banner.
  if (mainWindow && mainWindow.isFocused() && mainWindow.isVisible()) return;
  const t = desktopText(items);
  const n = new Notification({
    title: t.title,
    subtitle: t.subtitle,
    body: t.body,
    silent: false,
    urgency: items.some((i) => i.tone === 'failure') ? 'critical' : 'normal',
    timeoutType: 'default',
  });
  shownNotifications.add(n);
  const done = () => shownNotifications.delete(n);
  n.on('click', () => {
    openNotifications();
    done();
  });
  n.on('close', done);
  n.show();
  // Draw attention without stealing focus (taskbar flash on Windows/Linux, dock bounce on macOS).
  if (process.platform === 'darwin') app.dock?.bounce('informational');
  else mainWindow?.flashFrame(true);
}

/** The File / Help (and, in development, View) menus. The title bar drawn by the app opens them as native pop-ups. */
function appMenus(theme?: string): Record<AppMenuId, Electron.MenuItemConstructorOptions[]> {
  const send = (id: string) => () => mainWindow?.webContents.send('gg:notify', { type: 'menu', id });
  return {
    file: [
      {
        label: 'Add repository',
        submenu: [
          { label: 'Open existing repository…', click: send('repo-open') },
          { label: 'Create repository…', click: send('repo-create') },
          { label: 'Clone repository…', click: send('repo-clone') },
        ],
      },
      {
        label: 'Theme',
        submenu: (
          [
            ['system', 'Auto'],
            ['light', 'Light'],
            ['default', 'Dusk'],
            ['dark', 'Midnight'],
          ] as const
        ).map(([id, label]) => ({ label, type: 'radio' as const, checked: theme === id, click: send(`theme:${id}`) })),
      },
      { label: 'Accounts…', accelerator: 'CmdOrCtrl+Shift+A', click: send('accounts-hub') },
      { type: 'separator' },
      { label: 'Keyboard Shortcuts', accelerator: 'CmdOrCtrl+/', registerAccelerator: false, click: send('shortcuts') },
      { label: 'Git Cheat Sheet', click: send('cheatsheet') },
      { label: 'Git Best Practices', click: send('practices') },
      { type: 'separator' },
      {
        // Starts a fresh copy once this one has shut down the usual way (open shells and windows close cleanly first).
        label: 'Restart',
        click: () => {
          app.relaunch();
          app.quit();
        },
      },
      { label: 'Exit', role: 'quit', accelerator: process.platform === 'darwin' ? 'Cmd+Q' : 'Alt+F4' },
    ],
    view: [{ role: 'reload' }, { role: 'forceReload' }, { role: 'toggleDevTools' }, { type: 'separator' }, { role: 'resetZoom' }, { role: 'zoomIn' }, { role: 'zoomOut' }],
    help: [
      { label: 'Git Help Center', accelerator: 'F1', registerAccelerator: false, click: send('help') },
      { label: 'Check for Updates…', click: send('update') },
      { type: 'separator' },
      { label: 'Edition && License', click: send('edition') },
      { label: 'About Git Baba', click: send('about') },
    ],
  };
}

/** The application menu (the macOS menu bar; on Windows / Linux it is hidden behind the app's own title bar). */
function buildAppMenu(): Menu {
  const m = appMenus();
  return Menu.buildFromTemplate([
    { label: '&File', submenu: m.file },
    ...(isDev ? [{ label: '&View', submenu: m.view }] : []),
    { label: '&Help', submenu: m.help },
  ]);
}

/** Opens one menu under its title in the app's title bar; resolves when it closes. */
function popupAppMenu(id: AppMenuId, x: number, y: number, theme?: string): Promise<void> {
  return new Promise((resolve) => {
    if (!mainWindow || (id === 'view' && !isDev)) return resolve();
    Menu.buildFromTemplate(appMenus(theme)[id]).popup({ window: mainWindow, x: Math.round(x), y: Math.round(y), callback: () => resolve() });
  });
}

app.whenReady().then(() => {
  // Deny every permission request (camera, notifications, geolocation…).
  session.defaultSession.setPermissionRequestHandler((_wc, _perm, cb) => cb(false));
  session.defaultSession.setPermissionCheckHandler(() => false);

  Menu.setApplicationMenu(buildAppMenu());

  const userData = app.getPath('userData');
  migrateLegacyData(userData);
  const send = (channel: string, payload: unknown) => mainWindow?.webContents.send(channel, payload);
  const backend = startBackend({
    userData,
    encryptor: electronEncryptor,
    appVersion: app.getVersion(),
    getWindow: () => mainWindow,
    chrome: { popupMenu: popupAppMenu, devMenus: isDev },
    send,
    desktop: showDesktop,
    desktopSupported: Notification.isSupported(),
    // Unread count on the dock (macOS) / launcher (Linux Unity).
    badge: (n) => {
      if (process.platform !== 'win32') app.setBadgeCount(n);
    },
  });
  ctx = backend.ctx;
  registerIpc(ipcMain, backend.handlers, isTrustedSender);
  createWindow();
  mainWindow?.on('focus', () => mainWindow?.flashFrame(false));

  app.on('activate', () => {
    if (BrowserWindow.getAllWindows().length === 0) createWindow();
  });
});

app.on('web-contents-created', (_e, contents) => {
  contents.on('will-attach-webview', (e) => e.preventDefault());
});

app.on('before-quit', () => {
  // Drop (and revoke) any in-memory tokens and keys.
  ctx?.notifications?.stop();
  ctx?.vault.clear();
  ctx?.sessions.endAll();
  disposeTerminals();
});

app.on('window-all-closed', () => {
  if (process.platform !== 'darwin') app.quit();
});
