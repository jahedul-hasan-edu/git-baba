import { isValidElement, useEffect, useRef, useState, type ReactNode } from 'react';
import { useApp } from '../state/AppState';

export interface ResultAction {
  label: string;
  run: () => void;
  primary?: boolean;
  title?: string;
}

interface Props {
  tone: 'ok' | 'warn';
  title: ReactNode;
  /** One short line after the title. */
  subtitle?: ReactNode;
  /** The follow-ups; the primary one (or the first) becomes the snackbar's button. */
  actions?: ResultAction[];
  // Older fields of the outcome window, kept so existing callers still compile; the snackbar does not show them.
  chips?: ReactNode[];
  sha?: string | null;
  note?: ReactNode;
  details?: string;
  onClose: () => void;
}

/** The plain text of a React node (titles are written with markup). */
function textOf(n: ReactNode): string {
  if (n == null || typeof n === 'boolean') return '';
  if (typeof n === 'string' || typeof n === 'number') return String(n);
  if (Array.isArray(n)) return n.map(textOf).join('');
  if (isValidElement(n)) return textOf((n.props as { children?: ReactNode }).children);
  return '';
}

/**
 * The outcome of commit / push / pull / merge: no window any more. It shows one snackbar (success, or a warning
 * when the outcome needs attention) with the main next step as a button, and closes the operation's dialog.
 */
export function ResultCard({ tone, title, subtitle, actions = [], onClose }: Props) {
  const { toast } = useApp();
  const fired = useRef(false);
  useEffect(() => {
    if (fired.current) return;
    fired.current = true;
    const text = [textOf(title), textOf(subtitle)].filter(Boolean).join(' — ');
    const next = actions.find((x) => x.primary) ?? actions[0];
    const label = next ? next.label.replace(/^[^A-Za-z]+/, '').replace(/\s*[↗→]+$/, '') : '';
    toast(text, tone === 'ok' ? 'success' : 'warning', next ? { label, run: next.run } : undefined);
    onClose();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  return null;
}

/**
 * A deliberate confirm: press and hold (mouse, touch, Enter or Space) until the bar fills. Releasing early
 * cancels. Replaces a separate "I confirm" checkbox for actions that change shared history.
 */
export function HoldToConfirm({ label, holdingLabel = 'Keep holding…', disabled, danger, ms = 900, onConfirm }: { label: string; holdingLabel?: string; disabled?: boolean; danger?: boolean; ms?: number; onConfirm: () => void }) {
  const [p, setP] = useState(0);
  const raf = useRef<number | null>(null);
  const start = useRef(0);
  const done = useRef(false);

  const stop = () => {
    if (raf.current) cancelAnimationFrame(raf.current);
    raf.current = null;
    if (!done.current) setP(0);
  };
  const begin = () => {
    if (disabled || raf.current) return;
    done.current = false;
    start.current = performance.now();
    const tick = (t: number) => {
      const v = Math.min(1, (t - start.current) / ms);
      setP(v);
      if (v >= 1) {
        done.current = true;
        raf.current = null;
        onConfirm();
        window.setTimeout(() => setP(0), 400);
        return;
      }
      raf.current = requestAnimationFrame(tick);
    };
    raf.current = requestAnimationFrame(tick);
  };
  useEffect(() => () => stop(), []); // eslint-disable-line react-hooks/exhaustive-deps

  return (
    <button
      className={`btn hold-btn ${danger ? 'danger solid' : 'primary'} ${p > 0 ? 'holding' : ''}`}
      disabled={disabled}
      onPointerDown={begin}
      onPointerUp={stop}
      onPointerLeave={stop}
      onKeyDown={(e) => {
        if ((e.key === 'Enter' || e.key === ' ') && !e.repeat) {
          e.preventDefault();
          begin();
        }
      }}
      onKeyUp={(e) => (e.key === 'Enter' || e.key === ' ') && stop()}
      onBlur={stop}
      title="Press and hold to confirm (mouse, Enter or Space)"
    >
      <span className="hold-fill" style={{ transform: `scaleX(${p})` }} aria-hidden />
      <span className="hold-text">{p > 0 && p < 1 ? holdingLabel : label}</span>
    </button>
  );
}
