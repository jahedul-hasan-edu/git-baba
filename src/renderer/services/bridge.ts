// Installs `window.gitGuardian` when running inside Tauri, with the same shape the Electron
// preload exposes. Under Electron the preload already defined it, so this does nothing.
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';

type Callback = (event: unknown) => void;

function subscribe(name: string, callback: Callback): () => void {
  if (typeof callback !== 'function') return () => undefined;
  let stopped = false;
  let unlisten: (() => void) | null = null;
  void listen(name, (e) => callback(e.payload)).then((fn) => {
    if (stopped) fn();
    else unlisten = fn;
  });
  return () => {
    stopped = true;
    unlisten?.();
  };
}

export function installTauriBridge(): void {
  if (window.gitGuardian || !('__TAURI_INTERNALS__' in window)) return;
  window.gitGuardian = {
    invoke: (channel, payload) => invoke('ipc_invoke', { channel, payload: payload ?? null }),
    onProgress: (cb) => subscribe('gg:progress', cb),
    onNotify: (cb) => subscribe('gg:notify', cb),
    onTerm: (cb) => subscribe('gg:term', cb),
    // Native drop paths need Tauri's drag-drop events (disabled so HTML5 drops keep working); ported later.
    pathForFile: () => '',
  };
}

installTauriBridge();
