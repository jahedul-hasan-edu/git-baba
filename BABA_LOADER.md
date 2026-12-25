# Baba loader: implementation handoff

For the session that builds this into Git Baba. Paths are under `src/renderer/` unless they start with another folder. Written 25 December 2026 against the working tree on `develop`.

> **Built, and extended since:** `RepoOpening` is now `components/AppLoader.tsx`, fed by `services/loader.ts`. It also stands in for dialogs while they work. See `DESIGN_SYSTEM.md` 3.2.

Design: https://claude.ai/artifact/XeC3dW7RL8FEKHVgg8WC17#artboard-OpenSmall (private to the owner; everything needed is in this file).

## What to build

When a repository opens, a small **Baba** (the logo as a character) appears in the centre, over the lightly blurred app.

| Part | Decision |
| --- | --- |
| Size | 116px high |
| Background | The app itself, blurred **1.5px**. No dark cover |
| Title bar | Stays sharp and usable |
| Text | "Opening \<repository name>", then "Ready" |
| Progress bar | None. Only the ring in Baba's hand |
| While loading | Looks at the pointer, sways, blinks, hops when clicked |
| When ready | Hop, happy eyes, green check. Then the blur clears |

### Two differences from the mockup, both on purpose

1. **The ring turns instead of filling up.** The mockup's percentage was invented. Opening a repository reports no real progress, so a filling ring would be false. `Baba` has a `progress` prop for work that does (clone, for example).
2. **Quick openings show nothing.** `DESIGN_SYSTEM.md` 3.2 says nothing shows under 200ms. On a small repository the loader may rarely appear. This is `SHOW_AFTER_MS` in `RepoOpening.tsx`. **Ask the owner before lowering it.**

## Before editing

- Read `AGENTS.md`. For UI changes it requires the `component-docs` and `write-stories` skills first, and telling the owner about `/ui-review` at the end.
- The working tree already has many uncommitted changes. Don't reset, stash or reformat them. Don't commit unless asked.
- `tests/designSystem.test.ts` has limits that may only go down. The code below adds no `style={`, no `<button`, no raw colours outside `tokens.css` and no `!important`. Keep it that way.
- No new dependencies.

## 1. New file: `components/ui/Baba.tsx`

```tsx
import { useEffect, useId, useRef } from 'react';

interface BabaProps {
  /** busy: the ring in its hand turns. done: a hop, happy eyes and the green check. */
  mood?: 'busy' | 'done';
  /** Real progress from 0 to 1, when it is known. Without it the ring turns: never invent a number. */
  progress?: number;
  /** Height in px. */
  size?: number;
}

/** A value pulled towards a target by a spring. */
interface Spring {
  x: number;
  v: number;
}
const spring = (x: number): Spring => ({ x, v: 0 });
const pull = (s: Spring, to: number, stiffness: number, damping: number, dt: number) => {
  s.v += ((to - s.x) * stiffness - s.v * damping) * dt;
  s.x += s.v * dt;
};
const clamp = (v: number, max: number) => Math.max(-max, Math.min(max, v));
const n = (v: number) => v.toFixed(2);

const VIEW_W = 360;
const VIEW_H = 400;
const GRAVITY = 1300;
const LOW_MOTION = '(prefers-reduced-motion: reduce)';

/**
 * Baba: the logo come to life. The top commit is its head, the branch is its arm, and the check is what it holds.
 * It looks at the pointer and hops when clicked. Decorative: the text beside it says what is going on.
 *
 * The pose is written straight to the SVG on every frame, so nothing around it renders again.
 */
export function Baba({ mood = 'busy', progress, size = 116 }: BabaProps) {
  const svg = useRef<SVGSVGElement>(null);
  const now = useRef({ mood, progress });
  now.current = { mood, progress };
  const jump = useRef(0);
  const gradient = useId();

  useEffect(() => {
    const el = svg.current;
    if (!el) return;
    const part = (name: string) => el.querySelector<SVGElement>(`[data-part="${name}"]`)!;
    const body = part('body');
    const trunk = part('trunk');
    const arm = part('arm');
    const head = part('head');
    const eyes = part('eyes');
    const hand = part('hand');
    const ring = part('ring');
    const check = part('check');

    const lean = spring(0);
    const gazeX = spring(9);
    const gazeY = spring(4);
    const pop = spring(1);
    let handY = 160;
    let hop = 0;
    let hopSpeed = 0;
    let time = 0;
    let doneAt = -1;
    let pointer: { x: number; y: number } | null = null;

    const draw = (still: boolean) => {
      const done = now.current.mood === 'done';
      const wave = (speed: number, by: number) => (still ? 0 : Math.sin(time * speed) * by);
      const l = lean.x;
      const headX = 150 + l;
      const headY = 104 + wave(2.1, 3) + Math.abs(l) * 0.18;
      const bendX = 150 + l * 0.1;
      // Where the arm leaves the trunk: 30% of the way up its curve.
      const armX = 0.49 * 150 + 0.42 * bendX + 0.09 * headX;
      const armY = 0.49 * 335 + 0.42 * 220 + 0.09 * headY;
      const handX = 264 + l * 0.7 + (done ? wave(11, 13) : wave(2.6, 7));
      const goal = (done ? 128 : 160) + (still ? 0 : Math.cos(time * 2.6) * 5);
      handY = still ? goal : handY + (goal - handY) * 0.16;

      body.setAttribute('transform', `translate(0 ${n(-hop)})`);
      trunk.setAttribute('d', `M150 335Q${n(bendX)} 220 ${n(headX)} ${n(headY)}`);
      arm.setAttribute('d', `M${n(armX)} ${n(armY)}C${n(armX)} ${n(armY - 56)} ${n(handX - 2)} ${n(handY + 84)} ${n(handX)} ${n(handY + 20)}`);
      head.setAttribute('transform', `translate(${n(headX)} ${n(headY)}) rotate(${n(l * 0.35)})`);
      const blink = !still && time % 3.7 < 0.14 ? 0.12 : 1;
      eyes.setAttribute('transform', `translate(${n(gazeX.x)} ${n(gazeY.x)}) scale(1 ${blink})`);
      hand.setAttribute('transform', `translate(${n(handX)} ${n(handY)}) scale(${n(pop.x)})`);

      const known = now.current.progress;
      ring.setAttribute('stroke-dasharray', known === undefined ? '28 100' : `${n(Math.max(0, Math.min(1, known)) * 100)} 100`);
      ring.setAttribute('transform', `rotate(${known === undefined && !still ? n((time * 300) % 360) : -90})`);
      check.setAttribute('stroke-dasharray', `${done ? n(still ? 100 : Math.min(1, (time - doneAt) * 4) * 100) : 0} 100`);
    };

    const step = (dt: number) => {
      time += dt;
      const done = now.current.mood === 'done';
      if (done && doneAt < 0) {
        doneAt = time;
        hopSpeed = 330;
        pop.x = 0.7;
      } else if (!done) doneAt = -1;
      if (jump.current) {
        hopSpeed = jump.current;
        jump.current = 0;
      }
      pull(lean, (pointer ? clamp((pointer.x - 150) * 0.12, 30) : 0) + Math.sin(time * 1.7) * 5, 70, 9, dt);
      pull(gazeX, pointer ? clamp((pointer.x - 150) * 0.08, 14) : done ? 0 : 9, 120, 16, dt);
      pull(gazeY, pointer ? clamp((pointer.y - 110) * 0.08, 12) : done ? 0 : 4, 120, 16, dt);
      pull(pop, 1, 260, 14, dt);
      hopSpeed -= GRAVITY * dt;
      hop += hopSpeed * dt;
      if (hop < 0) {
        hop = 0;
        hopSpeed = hopSpeed < -160 ? -hopSpeed * 0.35 : 0; // one small bounce
      }
    };

    const low = window.matchMedia(LOW_MOTION);
    let frame = 0;
    let last = performance.now();
    const tick = (at: number) => {
      if (low.matches) draw(true);
      else {
        step(Math.min(0.04, Math.max(0, (at - last) / 1000)));
        draw(false);
      }
      last = at;
      frame = requestAnimationFrame(tick);
    };
    const onMove = (e: PointerEvent) => {
      const r = el.getBoundingClientRect();
      pointer = { x: ((e.clientX - r.left) / r.width) * VIEW_W, y: ((e.clientY - r.top) / r.height) * VIEW_H };
    };
    const onLeave = () => {
      pointer = null;
    };
    draw(low.matches);
    frame = requestAnimationFrame(tick);
    window.addEventListener('pointermove', onMove);
    document.documentElement.addEventListener('pointerleave', onLeave);
    return () => {
      cancelAnimationFrame(frame);
      window.removeEventListener('pointermove', onMove);
      document.documentElement.removeEventListener('pointerleave', onLeave);
    };
  }, []);

  return (
    <svg
      ref={svg}
      className={`ui-baba ${mood}`}
      viewBox={`0 0 ${VIEW_W} ${VIEW_H}`}
      width={Math.round((size * VIEW_W) / VIEW_H)}
      height={size}
      aria-hidden
      focusable="false"
      onClick={() => (jump.current = 400)}
    >
      <defs>
        <linearGradient id={gradient} gradientUnits="userSpaceOnUse" x1="0" y1="90" x2="0" y2="340">
          <stop className="ui-baba-a" offset="0" />
          <stop className="ui-baba-b" offset="1" />
        </linearGradient>
      </defs>
      <g data-part="body">
        <path data-part="arm" fill="none" stroke={`url(#${gradient})`} strokeWidth="24" strokeLinecap="round" />
        <path data-part="trunk" fill="none" stroke={`url(#${gradient})`} strokeWidth="24" />
        <circle className="ui-baba-node" cx="150" cy="335" r="25" />
        <g data-part="head">
          <circle className="ui-baba-node" r="42" />
          <g data-part="eyes" className="ui-baba-eyes">
            <ellipse cx="-13" rx="5.5" ry="9" />
            <ellipse cx="13" rx="5.5" ry="9" />
          </g>
          <path className="ui-baba-smile" d="M-21 3q7-11 14 0M7 3q7-11 14 0" />
        </g>
        <g data-part="hand">
          <circle className="ui-baba-hand" r="34" />
          <circle data-part="ring" className="ui-baba-ring" r="34" pathLength="100" />
          <path data-part="check" className="ui-baba-check" d="M-15 1-5 11 14-10" pathLength="100" />
        </g>
      </g>
    </svg>
  );
}
```

## 2. New file: `components/RepoOpening.tsx`

```tsx
import { useEffect, useRef, useState } from 'react';
import { Baba } from './ui/Baba';

/** Nothing shows for an opening shorter than this, so quick ones don't flash (DESIGN_SYSTEM.md, 3.2). */
const SHOW_AFTER_MS = 200;
/** Once shown it stays at least this long, so it never blinks. */
const MIN_BUSY_MS = 500;
/** How long the happy face stays before the blur clears. */
const DONE_MS = 550;
/** Matches the fade in ui.css (.repo-opening). */
const FADE_MS = 200;
/** After this the label also counts the seconds, like the skeletons do. */
const SLOW_S = 4;

export type OpeningPhase = 'hidden' | 'busy' | 'done' | 'closing';
export interface Opening {
  phase: OpeningPhase;
  name: string;
}

/**
 * Turns "this repository is opening" (its name, or null) into the loader's phases. Give the phase to `.shell`
 * (class `opening-<phase>`) and to <RepoOpening>.
 */
export function useRepoOpening(name: string | null): Opening {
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
    } else if (phase.current !== 'hidden') {
      const wait = Math.max(0, MIN_BUSY_MS - (performance.now() - shownAt.current));
      later(wait, () => go('done'));
      later(wait + DONE_MS, () => go('closing'));
      later(wait + DONE_MS + FADE_MS, () => go('hidden'));
    }
    return () => timers.forEach((t) => window.clearTimeout(t));
  }, [name]);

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
      {!ready && <Slow key={name} />}
    </div>
  );
}

/** The seconds so far, once it takes long. Outside the status text, so it isn't read out every second. */
function Slow() {
  const [s, setS] = useState(0);
  useEffect(() => {
    const id = window.setInterval(() => setS((v) => v + 1), 1000);
    return () => window.clearInterval(id);
  }, []);
  return s >= SLOW_S ? (
    <span className="repo-opening-time" aria-hidden>
      {s}s
    </span>
  ) : null;
}
```

## 3. Tokens: `styles/tokens.css`

A white head would vanish on the Light theme, so Baba has two tokens of its own. Add to the existing blocks:

```css
/* in :root, after --brand-b */
--baba-node: #ffffff; /* Baba's head and foot */
--baba-face: #10141b; /* its eyes and smile */

/* in :root[data-theme='light'] */
--baba-node: #1f2328;
--baba-face: #ffffff;
```

## 4. Styles: end of `styles/ui.css`

```css
/* ---------- Baba: the living logo ---------- */
.ui-baba { display: block; flex: none; overflow: visible; }
.ui-baba-a { stop-color: var(--brand-a); }
.ui-baba-b { stop-color: var(--brand-b); }
.ui-baba-node { fill: var(--baba-node); }
.ui-baba-eyes { fill: var(--baba-face); }
.ui-baba-smile { fill: none; stroke: var(--baba-face); stroke-width: 4.5; stroke-linecap: round; opacity: 0; }
.ui-baba-hand { fill: var(--bg-2); stroke: var(--border-2); stroke-width: 9; }
.ui-baba-ring { fill: none; stroke: var(--ok); stroke-width: 9; stroke-linecap: round; }
.ui-baba-check { fill: none; stroke: var(--on-status); stroke-width: 8.5; stroke-linecap: round; stroke-linejoin: round; opacity: 0; }
.ui-baba.done .ui-baba-eyes { opacity: 0; }
.ui-baba.done .ui-baba-smile, .ui-baba.done .ui-baba-check { opacity: 1; }
.ui-baba.done .ui-baba-hand { fill: var(--ok); stroke: var(--ok); }
.ui-baba.done .ui-baba-ring { opacity: 0; }

/* ---------- opening a repository: Baba over the lightly blurred app; the title bar stays sharp ---------- */
.shell[class*='opening-'] > :not(.titlebar, .repo-opening) { transition: filter 200ms ease-out; }
.shell:is(.opening-busy, .opening-done) > :not(.titlebar, .repo-opening) { filter: blur(1.5px); }
.repo-opening {
  position: fixed;
  inset: var(--titlebar-h) 0 0;
  z-index: var(--z-bar);
  display: flex;
  flex-direction: column;
  align-items: center;
  justify-content: center;
  gap: var(--s-4);
  color: var(--text);
  font-size: var(--fs-sm);
  font-weight: var(--fw-semibold);
  text-shadow: 0 0 4px var(--bg), 0 0 10px var(--bg);
  pointer-events: none;
  animation: repo-opening-in 200ms ease-out backwards;
}
.repo-opening .ui-baba { pointer-events: auto; }
.repo-opening.closing { opacity: 0; transition: opacity 200ms ease-out; }
.repo-opening-time { position: absolute; top: calc(50% + 78px); color: var(--text-2); font-size: var(--fs-xs); font-weight: var(--fw-regular); font-variant-numeric: tabular-nums; }
@keyframes repo-opening-in { from { opacity: 0; } }
@media (prefers-reduced-motion: reduce) {
  .repo-opening { animation: none; }
  .repo-opening.closing, .shell[class*='opening-'] > :not(.titlebar, .repo-opening) { transition: none; }
}
```

## 5. Connect it

This part was written from reading the code. It has **not been run in the app**, so check it against the current files.

**`state/AppState.tsx`**: remember which repository is opening.

```tsx
// AppStateValue
/** The repository being opened, until its page has what it needs to show. */
openingRepoId: string | null;
/** RepoView calls this once the repository can be shown. */
repoOpened: (id: string) => void;

// in AppStateProvider
const [openingRepoId, setOpeningRepoId] = useState<string | null>(null);
const repoOpened = useCallback((id: string) => setOpeningRepoId((cur) => (cur === id ? null : cur)), []);
const shown = useRef({ id: activeRepoId, view });
shown.current = { id: activeRepoId, view };

const selectRepo = useCallback((id: string | null) => {
  // Only when RepoView mounts again: picking the repository already on screen loads nothing.
  const again = id === shown.current.id && shown.current.view === 'repo';
  if (!again) setOpeningRepoId(id);
  setActiveRepoId(id);
  setViewRaw(id ? 'repo' : 'welcome');
  setRepoTab('changes');
}, []);
```

Add `openingRepoId` and `repoOpened` to the `value` object and to its `useMemo` dependency list.

**`pages/RepoView.tsx`**: say when it is ready. Put this after `status` is declared and before the first `return`.

```tsx
// The status is read (or failed: the page shows that itself) and the right account is in use.
const opened = !status.loading && !switchingAccount;
useEffect(() => {
  if (opened && repoId) repoOpened(repoId);
}, [opened, repoId, repoOpened]);
```

Get `repoOpened` from the existing `useApp()` call. `switchingAccount` is already there.

**`App.tsx`**, in `Main`:

```tsx
const { openingRepoId, /* …existing… */ } = useApp();
const opening = useRepoOpening(view === 'repo' && activeRepo && activeRepo.id === openingRepoId ? activeRepo.name : null);

<div className={`shell ${opening.phase === 'hidden' ? '' : `opening-${opening.phase}`}`}>
  {/* …existing children… */}
  <RepoOpening {...opening} />
</div>
```

`RepoOpening` must be a **direct child of `.shell`**: the blur applies to its siblings.

## 6. Stories

Follow the `write-stories` skill. Suggested cases:

- `components/ui/Baba.stories.tsx`: Busy, Done, WithProgress (`progress: 0.6`), Small (`size: 64`)
- `components/RepoOpening.stories.tsx`: Busy and Done, over some sample content inside a `.shell`, in all three themes

## 7. Check

```sh
npm run typecheck
npm test
npx storybook tools test run --changed
npm run dev
```

In the app:

- [ ] A quick opening shows no flash
- [ ] A large repository shows Baba, then "Ready", then clears
- [ ] Picking another repository while one is opening changes the name and doesn't get stuck
- [ ] Picking the repository already on screen shows nothing
- [ ] A missing folder, a signed-out account and a repository of another account never leave the blur on
- [ ] The header and the Changes panel don't jump when the blur starts or ends. `filter` creates a new stacking context, and this app has a panel that rises over the header
- [ ] The title bar buttons work the whole time
- [ ] Dusk, Midnight and Light all look right
- [ ] With reduced motion on in the system, Baba stands still

To see it on a small repository, set `SHOW_AFTER_MS` to `0` for a moment, or delay `git:status`.

## Already tested, and not

**Tested** in Chromium with React 19, StrictMode, this app's real `tokens.css`, `styles.css` and `ui.css`, and its TypeScript settings:

- Both components type-check
- Opening in 120ms shows nothing. Opening in 300ms: shown at about 0.2s, "Ready" at about 0.7s, gone by about 1.5s
- Switching repository part-way, the seconds counter after 4s, and clicks passing through to the app
- Dusk and Light screenshots, busy and done. Midnight with reduced motion, busy only

**Not tested:** step 5, the Tauri window (WebView2 on Windows), stories, and blur speed on very large pages.

## Behaviour worth keeping

- The app under the blur stays clickable, so someone can leave a slow repository. Only Baba catches clicks.
- An error needs no special pose. Loading ends, the loader leaves, and the page shows its own error.
- The history list has its own skeleton, and may still be loading when Baba leaves. That is fine.
- The existing spinners, skeletons and hourglass stay as they are.
