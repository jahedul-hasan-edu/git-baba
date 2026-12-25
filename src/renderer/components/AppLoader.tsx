import { useEffect, useRef, useState } from 'react';
import { Baba } from './ui/Baba';
import { Seconds } from './ui/Loading';

/** Nothing shows for an opening shorter than this, so quick ones don't flash (DESIGN_SYSTEM.md, 3.2). */
const SHOW_AFTER_MS = 200;
/** Once shown it stays at least this long, so it never blinks. */
const MIN_BUSY_MS = 500;
/** How long the happy face stays before the blur clears. */
const DONE_MS = 550;
/** Matches the fade in ui.css (.repo-opening). */
const FADE_MS = 200;

export type OpeningPhase = 'hidden' | 'busy' | 'done' | 'closing';
export interface Opening {
  phase: OpeningPhase;
  name: string;
}

/**
 * Turns "this repository is opening" (its name, or null) into the loader's phases. Give the phase to `.shell`
 * (class `opening-<phase>`) and to <RepoOpening>. `away`: another screen is showing, so the loader leaves at
 * once, without saying "Ready".
 */
export function useRepoOpening(name: string | null, away = false): Opening {
  const [opening, setOpening] = useState<Opening>({ phase: 'hidden', name: '' });
  const phase = useRef<OpeningPhase>('hidden');
  const shownAt = useRef(0);

  useEffect(() => {
    const timers: number[] = [];
    const later = (ms: number, fn: () => void) => timers.push(window.setTimeout(fn, ms));
    const go = (next: OpeningPhase, label?: string) => {
      phase.current = next;
      setOpening((o) => ({ phase: next, name: label ?? o.name }));
    };
    if (name !== null) {
      const show = () => {
        if (phase.current !== 'busy') shownAt.current = performance.now();
        go('busy', name);
      };
      if (phase.current === 'hidden') later(SHOW_AFTER_MS, show);
      else show(); // another repository was picked while the loader is up
    } else if (away) {
      if (phase.current !== 'hidden') go('hidden');
    } else if (phase.current !== 'hidden') {
      const wait = Math.max(0, MIN_BUSY_MS - (performance.now() - shownAt.current));
      later(wait, () => go('done'));
      later(wait + DONE_MS, () => go('closing'));
      later(wait + DONE_MS + FADE_MS, () => go('hidden'));
    }
    return () => timers.forEach((t) => window.clearTimeout(t));
  }, [name, away]);

  return opening;
}

/** Baba over the lightly blurred app while a repository opens. The app underneath stays usable. */
export function RepoOpening({ phase, name }: Opening) {
  if (phase === 'hidden') return null;
  const ready = phase !== 'busy';
  return (
    <div className={`repo-opening ${phase}`}>
      <Baba mood={ready ? 'done' : 'busy'} />
      <span role="status">{ready ? 'Ready' : `Opening ${name}`}</span>
      {!ready && <Seconds key={name} />}
    </div>
  );
}
