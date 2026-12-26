import { useEffect, useId, useRef } from 'react';
import { useDialog } from './dialog';
import { Icon } from './Icon';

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

/**
 * Baba as small as an icon, for a button or a line of text: the same body with fewer, thicker parts. CSS moves it,
 * so a list can hold many. Decorative, like Baba. Baba never shows in a dialog: a still clock stands there instead.
 */
export function BabaMini() {
  if (useDialog()) return <Icon name="clock" size={14} />;
  return (
    <svg className="ui-baba-mini" viewBox="0 0 24 32" aria-hidden focusable="false">
      <g className="ui-baba-mini-body">
        <path className="ui-baba-mini-arm" d="M7 23.5C7 17 19 20 19 15" />
        <path className="ui-baba-mini-trunk" d="M7 27V9" />
        <circle className="ui-baba-mini-node" cx="7" cy="27.5" r="3.5" />
        <circle className="ui-baba-mini-node" cx="7" cy="7.5" r="5.5" />
        <circle className="ui-baba-mini-hand" cx="19" cy="11" r="3.75" pathLength="100" />
      </g>
    </svg>
  );
}
