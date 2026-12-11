// The desktop shell the backend runs in (Electron today, Tauri via the Node sidecar).
// IPC handlers use these wrappers instead of importing `electron`, so the same handler
// code runs in both shells. index.ts installs the Electron host; sidecar.ts installs one
// that forwards each call to the Rust front door.

export interface OpenDialogOptions {
  title?: string;
  defaultPath?: string;
  buttonLabel?: string;
  filters?: { name: string; extensions: string[] }[];
  properties?: string[];
}
export interface SaveDialogOptions {
  title?: string;
  defaultPath?: string;
  buttonLabel?: string;
  filters?: { name: string; extensions: string[] }[];
}

/** The parts of a window the handlers use. */
export interface HostWindow {
  isDestroyed(): boolean;
  webContents: { send(channel: string, payload: unknown): void };
  setTitleBarOverlay(o: { color: string; symbolColor: string }): void;
  setBackgroundColor(color: string): void;
}

export interface Host {
  clipboard: {
    readText(): string | Promise<string>;
    writeText(text: string): void | Promise<void>;
    clear(): void | Promise<void>;
  };
  dialog: {
    showOpenDialog(win: HostWindow | null, opts: OpenDialogOptions): Promise<{ canceled: boolean; filePaths: string[] }>;
    showSaveDialog(win: HostWindow | null, opts: SaveDialogOptions): Promise<{ canceled: boolean; filePath?: string }>;
  };
  shell: {
    openExternal(url: string): Promise<void>;
    /** Resolves to '' on success, otherwise an error message (Electron's contract). */
    openPath(path: string): Promise<string>;
    showItemInFolder(path: string): void;
    trashItem(path: string): Promise<void>;
  };
  app: { quit(): void };
}

let current: Host | null = null;

export function setHost(host: Host): void {
  current = host;
}

function host(): Host {
  if (!current) throw new Error('Host not installed');
  return current;
}

// Drop-in replacements for the electron modules the handlers used.
export const clipboard = {
  readText: async () => host().clipboard.readText(),
  writeText: async (text: string) => host().clipboard.writeText(text),
  clear: async () => host().clipboard.clear(),
};

export const dialog = {
  showOpenDialog(a: HostWindow | OpenDialogOptions, b?: OpenDialogOptions) {
    return b ? host().dialog.showOpenDialog(a as HostWindow, b) : host().dialog.showOpenDialog(null, a as OpenDialogOptions);
  },
  showSaveDialog(a: HostWindow | SaveDialogOptions, b?: SaveDialogOptions) {
    return b ? host().dialog.showSaveDialog(a as HostWindow, b) : host().dialog.showSaveDialog(null, a as SaveDialogOptions);
  },
};

export const shell = {
  openExternal: (url: string) => host().shell.openExternal(url),
  openPath: (p: string) => host().shell.openPath(p),
  showItemInFolder: (p: string) => host().shell.showItemInFolder(p),
  trashItem: (p: string) => host().shell.trashItem(p),
};

export const app = {
  quit: () => host().app.quit(),
};
