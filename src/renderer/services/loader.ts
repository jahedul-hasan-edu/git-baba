import { useLayoutEffect, useRef, useSyncExternalStore } from 'react';

/** Nothing shows for work shorter than this, so quick work doesn't flash (DESIGN_SYSTEM.md, 3.2). */
const SHOW_AFTER_MS = 200;
/** Once shown it stays at least this long, so it never blinks. */
const MIN_BUSY_MS = 500;
/** Work that follows at once (merge, then open) carries on without the loader leaving in between. */
const GRACE_MS = 50;
/** How long the happy face stays before the blur clears. */
const DONE_MS = 550;
/** Matches the fade in ui.css (.app-loader). */
const FADE_MS = 200;

/** Something that runs now, shown by Baba in the middle of the app. */
export interface Task {
  /** What is going on, in a few words: "Merging feature/login into main". */
  text?: string;
  /** Baba hops and says this at the end: "Ready". */
  done?: string;
  /** Real progress from 0 to 1, when it is known. */
  progress?: number;
  /** The work can be stopped: a button under the text, and Escape. */
  stop?: { label: string; run: () => void };
  /** A dialog runs it: every dialog steps aside while Baba shows. */
  dialog?: boolean;
}

export type LoaderPhase = 'hidden' | 'busy' | 'done' | 'closing';
interface View {
  phase: LoaderPhase;
  task: Task;
}

const HIDDEN: View = { phase: 'hidden', task: {} };
/** Everything that runs now, in the order it started. */
let running: { task: Task }[] = [];
let view = HIDDEN;
let startedAt = 0;
let shownAt = 0;
let timers: number[] = [];
const listeners = new Set<() => void>();

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  return () => void listeners.delete(listener);
};
const show = (next: View) => {
  if (next.phase === view.phase && next.task === view.task) return;
  view = next;
  listeners.forEach((l) => l());
};
const later = (ms: number, fn: () => void) => timers.push(window.setTimeout(fn, ms));
const forget = () => {
  timers.forEach((t) => window.clearTimeout(t));
  timers = [];
};

/** What Baba speaks for: a dialog's work before the rest, and the latest that has something to say. */
function current(): Task | undefined {
  const tasks = running.map((r) => r.task);
  const dialogs = tasks.filter((t) => t.dialog);
  const from = dialogs.length ? dialogs : tasks;
  return from.filter((t) => t.text).at(-1) ?? from.at(-1);
}

function settle() {
  forget();
  if (running.length) {
    const busy = () => {
      if (view.phase !== 'busy') shownAt = performance.now();
      show({ phase: 'busy', task: current()! });
    };
    if (view.phase === 'hidden') later(Math.max(0, SHOW_AFTER_MS - (performance.now() - startedAt)), busy);
    else busy();
    return;
  }
  const { phase, task } = view;
  if (phase === 'hidden') return;
  const wait = phase === 'busy' ? Math.max(GRACE_MS, MIN_BUSY_MS - (performance.now() - shownAt)) : 0;
  if (phase === 'busy' && task.done) later(wait, () => show({ phase: 'done', task }));
  const leave = phase === 'closing' ? 0 : wait + (task.done ? DONE_MS : 0);
  if (phase !== 'closing') later(leave, () => show({ phase: 'closing', task }));
  later(leave + FADE_MS, () => show(HIDDEN));
}

/** Says what runs now; null when nothing does. Baba shows it in the middle of the app until it ends. */
export function useTask(task: Task | null) {
  const latest = useRef(task);
  latest.current = task;
  const mine = useRef<{ task: Task }>({ task: {} }).current;
  const on = task !== null;

  useLayoutEffect(() => {
    if (!task) return;
    mine.task = { ...task, stop: task.stop && { label: task.stop.label, run: () => latest.current?.stop?.run() } };
    if (running.includes(mine)) settle();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [task?.text, task?.done, task?.progress, task?.stop?.label, task?.dialog]);

  useLayoutEffect(() => {
    if (!on) return;
    if (!running.length) startedAt = performance.now();
    running = [...running, mine];
    settle();
    return () => {
      running = running.filter((r) => r !== mine);
      settle();
    };
  }, [on, mine]);
}

/** What the loader shows now. */
export const useLoader = () => useSyncExternalStore(subscribe, () => view);

export const useLoaderPhase = () => useSyncExternalStore(subscribe, () => view.phase);

/** True while Baba speaks for a dialog: dialogs are out of sight then, and come back when it leaves. */
export const useDialogsAside = () => useSyncExternalStore(subscribe, () => view.phase === 'busy' && !!view.task.dialog);

/** Another screen shows now: a loader that only waits to say goodbye leaves at once. */
export function leaveLoader() {
  if (running.length || view.task.dialog) return;
  forget();
  show(HIDDEN);
}

/** Forgets everything, for the next story. */
export function resetLoader() {
  forget();
  running = [];
  show(HIDDEN);
}
