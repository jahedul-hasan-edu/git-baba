import { useSyncExternalStore } from 'react';
import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import type { TermEvent, TermShell } from '../../shared/api';
import { call, toFriendly } from './api';
import { isMac } from './keys';

/** One tab holds one or more side-by-side panes; every pane is its own shell. */
export interface TermTab {
  key: string;
  n: number;
  /** What it was started with: an id of `term:shells`, or 'default'. */
  shell: string;
  /** The name of that shell. */
  name: string;
  panes: string[];
  focus: string;
}
interface RepoTerms {
  tabs: TermTab[];
  active: string | null;
  counter: number;
}
export type TermMode = 'closed' | 'modal' | 'dock';
interface State {
  mode: TermMode;
  /** Hidden by Minimize: the button in the status bar stays lit and brings back `last`. */
  minimized: boolean;
  last: Exclude<TermMode, 'closed'>;
  repos: Record<string, RepoTerms>;
  busy: Record<string, boolean>;
  confirm: { title: string; text: string; label: string; run: () => void } | null;
  error: string | null;
  /** The shells of this computer, the default one first. Empty until they were asked for. */
  shells: TermShell[];
}

let state: State = { mode: 'closed', minimized: false, last: 'dock', repos: {}, busy: {}, confirm: null, error: null, shells: [] };
const listeners = new Set<() => void>();
function set(patch: Partial<State>) {
  state = { ...state, ...patch };
  listeners.forEach((l) => l());
}
export function useTerminals(): State {
  return useSyncExternalStore(
    (l) => {
      listeners.add(l);
      return () => {
        listeners.delete(l);
      };
    },
    () => state,
  );
}

// ---------------------------------------------------------------------------
// xterm instances live for the whole session, so switching repos keeps scrollback.
// ---------------------------------------------------------------------------
interface View {
  term: Terminal;
  fit: FitAddon;
  el: HTMLDivElement;
  opened: boolean;
}
const views = new Map<string, View>();
const early = new Map<string, string>();

function cssVar(name: string, fallback: string) {
  return getComputedStyle(document.documentElement).getPropertyValue(name).trim() || fallback;
}

/** Colours from the active theme, read again whenever the theme changes. */
function termTheme() {
  const light = document.documentElement.dataset.theme === 'light';
  return {
    background: cssVar('--code-bg', light ? '#ffffff' : '#0b0e14'),
    foreground: cssVar('--text', light ? '#1f2328' : '#e6e8ee'),
    cursor: cssVar('--selected-line', '#7b6cf6'),
    selectionBackground: `${cssVar('--selected-line', '#7b6cf6')}59`, // 35%
  };
}

new MutationObserver(() => {
  const theme = termTheme();
  views.forEach((v) => {
    v.term.options.theme = theme;
  });
}).observe(document.documentElement, { attributes: true, attributeFilter: ['data-theme', 'class'] });

/** `pastes`: the shell takes Ctrl+V itself, as PowerShell does, where several lines then stay one edit. */
function makeView(id: string, pastes: boolean): View {
  const term = new Terminal({
    fontFamily: cssVar('--font-mono', 'Consolas, monospace'),
    fontSize: 12,
    lineHeight: 1.25,
    cursorBlink: true,
    scrollback: 5000,
    allowProposedApi: false,
    theme: termTheme(),
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  // Copy: Ctrl+C with a selection (no selection still sends ^C), Ctrl+Shift+C always; right-click copies too.
  term.attachCustomKeyEventHandler((e) => {
    const key = e.key.toLowerCase();
    if (e.type !== 'keydown' || !e.ctrlKey || e.altKey) return true;
    // Paste: left to the browser, whose paste goes to the terminal as text. Most shells would only get a ^V.
    if (key === 'v') return isMac || (pastes && !e.shiftKey && !state.busy[id]);
    if (key !== 'c') return true;
    const sel = term.getSelection();
    if (!sel && !e.shiftKey) return true;
    e.preventDefault();
    if (sel) {
      void call('app:copyText', { text: sel }).catch(() => undefined);
      term.clearSelection();
    }
    return false;
  });
  term.onData((data) => void call('term:write', { id, data }).catch(() => undefined));
  const el = document.createElement('div');
  el.className = 'term-xterm';
  el.addEventListener('contextmenu', (e) => {
    const sel = term.getSelection();
    if (!sel) return;
    e.preventDefault();
    void call('app:copyText', { text: sel }).catch(() => undefined);
    term.clearSelection();
  });
  const v: View = { term, fit, el, opened: false };
  views.set(id, v);
  const pending = early.get(id);
  if (pending) {
    term.write(pending);
    early.delete(id);
  }
  return v;
}

/** Puts the terminal's element into `host` and keeps it sized to it. */
export function attachView(id: string, host: HTMLElement): () => void {
  const v = views.get(id);
  if (!v) return () => undefined;
  host.appendChild(v.el);
  if (!v.opened) {
    v.term.open(v.el);
    v.opened = true;
  }
  let last = '';
  const refit = () => {
    if (!host.clientWidth || !host.clientHeight) return;
    try {
      v.fit.fit();
    } catch {
      return;
    }
    const key = `${v.term.cols}x${v.term.rows}`;
    if (key !== last) {
      last = key;
      void call('term:resize', { id, cols: v.term.cols, rows: v.term.rows }).catch(() => undefined);
    }
  };
  const ro = new ResizeObserver(() => requestAnimationFrame(refit));
  ro.observe(host);
  requestAnimationFrame(refit);
  return () => {
    ro.disconnect();
    if (v.el.parentElement === host) host.removeChild(v.el);
  };
}

export function focusView(id: string) {
  views.get(id)?.term.focus();
}

window.gitGuardian?.onTerm?.((raw) => {
  const e = raw as TermEvent;
  if (!e || typeof e.id !== 'string') return;
  if (e.type === 'data') {
    const v = views.get(e.id);
    if (v) v.term.write(e.data);
    else early.set(e.id, (early.get(e.id) ?? '') + e.data);
  } else if (e.type === 'busy') {
    set({ busy: { ...state.busy, [e.id]: e.busy } });
  } else if (e.type === 'exit') {
    dropPane(e.id);
  }
});

// A reloaded window (or hot reload) cannot reattach to shells it no longer knows: stop them.
void call('term:busy')
  .then((b) => Object.keys(b).forEach((id) => void call('term:kill', { id }).catch(() => undefined)))
  .catch(() => undefined);

// ---------------------------------------------------------------------------
// Actions
// ---------------------------------------------------------------------------
const repoOf = (repoId: string): RepoTerms => state.repos[repoId] ?? { tabs: [], active: null, counter: 0 };
function putRepo(repoId: string, r: RepoTerms) {
  set({ repos: { ...state.repos, [repoId]: r } });
}

const fail = (err: unknown) => set({ error: toFriendly(err).message });

/** Asks again each time: Git Bash may have been installed since. False when it failed. */
export async function loadShells(): Promise<boolean> {
  try {
    set({ shells: await call('term:shells') });
    return true;
  } catch (err) {
    fail(err);
    return false;
  }
}

async function spawn(repoId: string, shell: string): Promise<{ id: string; name: string } | null> {
  try {
    const { id, shell: name } = await call('term:create', { repoId, cols: 100, rows: 28, ...(shell !== 'default' && { shell }) });
    makeView(id, name === 'PowerShell');
    return { id, name };
  } catch (err) {
    fail(err);
    return null;
  }
}

async function newTab(repoId: string, shell: string) {
  const started = await spawn(repoId, shell);
  if (!started) return;
  const { id, name } = started;
  const r = repoOf(repoId);
  const n = r.counter + 1;
  const tab: TermTab = { key: `k${id}`, n, shell, name, panes: [id], focus: id };
  putRepo(repoId, { tabs: [...r.tabs, tab], active: tab.key, counter: n });
  requestAnimationFrame(() => focusView(id));
}

export async function splitTab(repoId: string) {
  const r = repoOf(repoId);
  const tab = r.tabs.find((t) => t.key === r.active);
  if (!tab || tab.panes.length >= 4) return;
  const id = (await spawn(repoId, tab.shell))?.id;
  if (!id) return;
  const cur = repoOf(repoId);
  putRepo(repoId, { ...cur, tabs: cur.tabs.map((t) => (t.key === tab.key ? { ...t, panes: [...t.panes, id], focus: id } : t)) });
  requestAnimationFrame(() => focusView(id));
}

export function selectTab(repoId: string, key: string) {
  putRepo(repoId, { ...repoOf(repoId), active: key });
  const t = repoOf(repoId).tabs.find((x) => x.key === key);
  if (t) requestAnimationFrame(() => focusView(t.focus));
}

export function focusPane(repoId: string, tabKey: string, id: string) {
  const r = repoOf(repoId);
  const t = r.tabs.find((x) => x.key === tabKey);
  if (!t || t.focus === id) return;
  putRepo(repoId, { ...r, tabs: r.tabs.map((x) => (x.key === tabKey ? { ...x, focus: id } : x)) });
}

/** Removes a pane (and its tab when it was the last one) from whichever repo has it. */
function dropPane(id: string) {
  const v = views.get(id);
  if (v) {
    v.term.dispose();
    v.el.remove();
    views.delete(id);
  }
  early.delete(id);
  const busy = { ...state.busy };
  delete busy[id];
  const repos = { ...state.repos };
  const emptied: string[] = [];
  for (const [repoId, r] of Object.entries(repos)) {
    const tab = r.tabs.find((t) => t.panes.includes(id));
    if (!tab) continue;
    const panes = tab.panes.filter((p) => p !== id);
    let tabs: TermTab[];
    let active = r.active;
    if (panes.length) {
      tabs = r.tabs.map((t) => (t.key === tab.key ? { ...t, panes, focus: t.focus === id ? panes[panes.length - 1] : t.focus } : t));
    } else {
      const i = r.tabs.findIndex((t) => t.key === tab.key);
      tabs = r.tabs.filter((t) => t.key !== tab.key);
      if (active === tab.key) active = tabs[Math.min(i, tabs.length - 1)]?.key ?? null;
    }
    repos[repoId] = { ...r, tabs, active, counter: tabs.length ? r.counter : 0 };
    if (!tabs.length) emptied.push(repoId);
  }
  set({ repos, busy });
  emptied.forEach(hideEmpty);
}

function kill(ids: string[]) {
  for (const id of ids) {
    void call('term:kill', { id }).catch(() => undefined);
    dropPane(id);
  }
}

function guarded(ids: string[], what: string) {
  if (ids.some((id) => state.busy[id])) set({ confirm: { title: 'Close terminal', text: `A command is still running. Close ${what} and stop it?`, label: 'Close and stop', run: () => kill(ids) } });
  else kill(ids);
}

export function closePane(id: string) {
  guarded([id], 'this terminal');
}
export function closeTabKey(repoId: string, key: string) {
  const t = repoOf(repoId).tabs.find((x) => x.key === key);
  if (t) guarded(t.panes, t.panes.length > 1 ? 'these terminals' : 'this terminal');
}
/** Ends every terminal of the repository, and the panel with them. Always asks first: one click would end them all. */
export function closeAll(repoId: string) {
  const ids = () => repoOf(repoId).tabs.flatMap((t) => t.panes);
  const n = ids().length;
  if (!n) return setMode('closed');
  const running = ids().some((id) => state.busy[id]);
  set({
    confirm: {
      title: n > 1 ? `Close ${n} terminals` : 'Close terminal',
      text: running ? 'Commands that are still running will be stopped.' : `${n > 1 ? 'Their' : 'Its'} output will be lost.`,
      label: n > 1 ? 'Close all' : 'Close terminal',
      run: () => kill(ids()),
    },
  });
}

export function answerConfirm(yes: boolean) {
  const c = state.confirm;
  set({ confirm: null });
  if (yes) c?.run();
}
export function clearError() {
  set({ error: null });
}

/** Each repository keeps its own terminal view (open, expanded, minimized); opening one never opens another's. */
type TermView = Pick<State, 'mode' | 'minimized' | 'last'>;
const termViews = new Map<string, TermView>();
let viewRepo: string | null = null;
export function showTerminalFor(repoId: string | null) {
  if (repoId === viewRepo) return;
  if (viewRepo) termViews.set(viewRepo, { mode: state.mode, minimized: state.minimized, last: state.last });
  viewRepo = repoId;
  set((repoId && termViews.get(repoId)) || { mode: 'closed', minimized: false, last: 'dock' });
}

export function setMode(mode: TermMode) {
  set(mode === 'closed' ? { mode, minimized: false } : { mode, minimized: false, last: mode });
}

/** Hides the terminal, keeping its shells and layout; the button in the status bar restores it. */
export function minimizeTerminal() {
  if (state.mode === 'closed') return;
  set({ last: state.mode, mode: 'closed', minimized: true });
}

const show = () => set({ mode: state.minimized ? state.last : 'dock', minimized: false });

/** The button in the status bar: shows the open terminals, or hides them. */
export function toggleTerminal() {
  if (state.mode === 'closed') show();
  else setMode('closed');
}

/** Without a terminal there is nothing to show: the panel goes too. */
function hideEmpty(repoId: string) {
  if (viewRepo && repoId !== viewRepo) termViews.delete(repoId);
  else setMode('closed');
}

/** Opens a terminal with this shell: an id of `shells`, or 'default'. */
export async function openShell(repoId: string, shell: string) {
  if (state.mode === 'closed') show();
  await newTab(repoId, shell);
  if (!repoOf(repoId).tabs.length) hideEmpty(repoId);
}

/** Opens the shell as administrator in a window of its own; Windows asks for permission first. */
export function openAsAdmin(repoId: string, shell: string) {
  void call('term:admin', { repoId, shell }).catch(fail);
}

export function repoBusy(s: State, repoId: string | null): boolean {
  if (!repoId) return false;
  return (s.repos[repoId]?.tabs ?? []).some((t) => t.panes.some((p) => s.busy[p]));
}
export function repoTerms(s: State, repoId: string): RepoTerms {
  return s.repos[repoId] ?? { tabs: [], active: null, counter: 0 };
}
