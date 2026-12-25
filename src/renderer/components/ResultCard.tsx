import { isValidElement, useEffect, useRef, type ReactNode } from 'react';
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
