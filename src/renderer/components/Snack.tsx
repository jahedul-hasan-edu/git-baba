import { useEffect, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';

export type SnackKind = 'ok' | 'info' | 'warn' | 'danger';

/** The stack snackbars render into (bottom right, above dialogs); App mounts it once. */
export const SNACK_ROOT_ID = 'snack-root';

/**
 * A notice shown as a snackbar instead of an inline banner. It stays while the component that shows it is
 * mounted (and its content applies); buttons inside keep working. × hides it until the content changes.
 */
export function Snack({ kind = 'info', children }: { kind?: SnackKind | string; children: ReactNode }) {
  const [root, setRoot] = useState<HTMLElement | null>(() => document.getElementById(SNACK_ROOT_ID));
  const [hidden, setHidden] = useState(false);
  useEffect(() => {
    if (!root) setRoot(document.getElementById(SNACK_ROOT_ID));
  }, [root]);
  if (!root || hidden) return null;
  const k = (['ok', 'info', 'warn', 'danger'].includes(kind) ? kind : 'info') as SnackKind;
  return createPortal(
    <div className={`toast snack ${k === 'ok' ? 'success' : k === 'info' ? 'info' : 'warning'} snack-${k}`} role={k === 'danger' || k === 'warn' ? 'alert' : 'status'}>
      <span className="toast-ico" aria-hidden>
        {k === 'ok' ? '✓' : k === 'info' ? 'i' : '!'}
      </span>
      <div className="toast-text snack-body">{children}</div>
      <button className="snack-x" onClick={() => setHidden(true)} aria-label="Dismiss" title="Dismiss">
        ×
      </button>
    </div>,
    root,
  );
}
