// The original TypeScript backend, run headless as a child of the Rust (Tauri) front door.
// Every IPC channel Rust has not ported yet falls back to here, so the app works at every step
// of the port. Protocol: one JSON object per line on stdin / stdout (see src-tauri/src/sidecar.rs).
//
//   Rust → here:  {t:'init', userData, key, version, secretsDir, devMenus}
//                 {t:'call', id, channel, payload}
//                 {t:'hostReply', id, ok, value?, error?}
//   here → Rust:  {t:'ready'} | {t:'result', id, res} | {t:'event', channel, payload}
//                 {t:'host', id, method, args}

// stdout carries the protocol only: anything a module logs goes to stderr.
for (const level of ['log', 'info', 'warn', 'debug'] as const) console[level] = (...a: unknown[]) => console.error(...a);

import * as crypto from 'node:crypto';
import * as readline from 'node:readline';
import { setHost, type HostWindow } from './host';
import { startBackend } from './bootstrap';
import { runHandler } from './ipc/register';
import { disposeTerminals } from './ipc/terminalHandlers';
import type { Encryptor } from './repositories/SecretStore';
import type { Handlers } from './ipc/handlers';
import type { AppContext } from './context';

interface InitMsg {
  t: 'init';
  userData: string;
  key: string;
  version: string;
  secretsDir?: string;
  devMenus?: boolean;
}

function write(msg: unknown): void {
  process.stdout.write(JSON.stringify(msg) + '\n');
}

// ---------------------------------------------------------------- host calls into Rust

let nextHostId = 1;
const pendingHost = new Map<number, { resolve: (v: unknown) => void; reject: (e: Error) => void }>();

function hostCall<T = unknown>(method: string, ...args: unknown[]): Promise<T> {
  const id = nextHostId++;
  return new Promise<T>((resolve, reject) => {
    pendingHost.set(id, { resolve: resolve as (v: unknown) => void, reject });
    write({ t: 'host', id, method, args });
  });
}

const fire = (method: string, ...args: unknown[]) => void hostCall(method, ...args).catch(() => undefined);

const send = (channel: string, payload: unknown) => write({ t: 'event', channel, payload });

const tauriWindow: HostWindow = {
  isDestroyed: () => false,
  webContents: { send },
  setTitleBarOverlay: (o) => fire('window.setTitleBarOverlay', o),
  setBackgroundColor: (c) => fire('window.setBackgroundColor', c),
};

setHost({
  clipboard: {
    readText: () => hostCall<string>('clipboard.readText'),
    writeText: (t) => hostCall<void>('clipboard.writeText', t),
    clear: () => hostCall<void>('clipboard.writeText', ''),
  },
  dialog: {
    showOpenDialog: (_win, opts) => hostCall('dialog.open', opts),
    showSaveDialog: (_win, opts) => hostCall('dialog.save', opts),
  },
  shell: {
    openExternal: (u) => hostCall<void>('shell.openExternal', u),
    openPath: (p) => hostCall<string>('shell.openPath', p),
    showItemInFolder: (p) => fire('shell.showItemInFolder', p),
    trashItem: (p) => hostCall<void>('shell.trashItem', p),
  },
  app: { quit: () => fire('app.quit') },
});

// ---------------------------------------------------------------- secrets

/** AES-256-GCM with a key the front door keeps in the OS keychain. Format: "GB1" | iv(12) | tag(16) | ciphertext. */
function keyEncryptor(keyB64: string): Encryptor {
  const key = Buffer.from(keyB64, 'base64');
  const ok = key.length === 32;
  return {
    isAvailable: () => ok,
    encrypt(plain) {
      const iv = crypto.randomBytes(12);
      const c = crypto.createCipheriv('aes-256-gcm', key, iv);
      const ct = Buffer.concat([c.update(plain, 'utf8'), c.final()]);
      return Buffer.concat([Buffer.from('GB1'), iv, c.getAuthTag(), ct]);
    },
    decrypt(data) {
      if (data.subarray(0, 3).toString() !== 'GB1') throw new Error('Unknown secret format');
      const d = crypto.createDecipheriv('aes-256-gcm', key, data.subarray(3, 15));
      d.setAuthTag(data.subarray(15, 31));
      return Buffer.concat([d.update(data.subarray(31)), d.final()]).toString('utf8');
    },
  };
}

// ---------------------------------------------------------------- main loop

let backend: { ctx: AppContext; handlers: Handlers } | null = null;

function init(msg: InitMsg): void {
  backend = startBackend({
    userData: msg.userData,
    encryptor: keyEncryptor(msg.key),
    secretsDir: msg.secretsDir ?? 'secrets-tauri',
    appVersion: msg.version,
    getWindow: () => tauriWindow,
    chrome: {
      popupMenu: (id, x, y, theme) => hostCall<void>('menu.popup', { id, x, y, theme }),
      devMenus: !!msg.devMenus,
    },
    send,
    // Desktop toasts arrive with the notification plugin (a later unit); the in-app bell still works.
    desktop: () => undefined,
    desktopSupported: false,
  });
  void backend.ctx.sessions.rememberDetected().catch(() => undefined);
  write({ t: 'ready' });
}

function shutdown(): void {
  backend?.ctx.notifications?.stop();
  backend?.ctx.vault.clear();
  backend?.ctx.sessions.endAll();
  disposeTerminals();
  process.exit(0);
}

const rl = readline.createInterface({ input: process.stdin, crlfDelay: Infinity });
rl.on('line', (line) => {
  let msg: { t?: string; [k: string]: unknown };
  try {
    msg = JSON.parse(line);
  } catch {
    return;
  }
  if (msg.t === 'init' && !backend) return init(msg as unknown as InitMsg);
  if (msg.t === 'call' && typeof msg.id === 'number' && typeof msg.channel === 'string') {
    const id = msg.id;
    if (!backend) return write({ t: 'result', id, res: { ok: false, error: { code: 'bridge', title: 'Not Ready', message: 'The application is still starting.', reasons: [], actions: [] } } });
    void runHandler(backend.handlers, msg.channel, msg.payload).then((res) => write({ t: 'result', id, res }));
    return;
  }
  if (msg.t === 'hostReply' && typeof msg.id === 'number') {
    const p = pendingHost.get(msg.id);
    pendingHost.delete(msg.id);
    if (!p) return;
    if (msg.ok) p.resolve(msg.value);
    else p.reject(new Error(typeof msg.error === 'string' ? msg.error : 'Host call failed'));
  }
});
rl.on('close', shutdown);
