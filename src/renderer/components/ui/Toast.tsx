import { useEffect, useRef, useState } from 'react';
import type { Toast } from '../../state/AppState';
import { BabaMini } from './Baba';
import { Button, IconButton } from './Button';
import { Icon } from './Icon';

/** Results leave after 5 s, or 10 s with a button; progress stays until the work is done. */
const stay = (t: Toast) => (t.kind === 'progress' ? null : t.action ? 10_000 : 5000);

function ToastItem({ toast: t, onDismiss }: { toast: Toast; onDismiss: (id: number) => void }) {
  const left = useRef(stay(t));
  // The time stands still while the pointer or the focus is on it.
  const [held, setHeld] = useState(false);
  useEffect(() => {
    if (left.current === null || held) return;
    const from = Date.now();
    const timer = window.setTimeout(() => onDismiss(t.id), left.current);
    return () => {
      window.clearTimeout(timer);
      left.current = Math.max(1000, (left.current ?? 0) - (Date.now() - from));
    };
  }, [held, onDismiss, t.id]);
  return (
    <div
      className={`ui-toast ui-toast-${t.kind}`}
      role="status"
      onMouseEnter={() => setHeld(true)}
      onMouseLeave={() => setHeld(false)}
      onFocus={() => setHeld(true)}
      onBlur={(e) => !e.currentTarget.contains(e.relatedTarget) && setHeld(false)}
    >
      <span className="ui-toast-ico">{t.kind === 'progress' ? <BabaMini /> : <Icon name={t.kind === 'success' ? 'ok' : t.kind === 'warning' ? 'warn' : 'info'} />}</span>
      <span className="ui-toast-text">{t.text}</span>
      {t.action && (
        <Button
          size="sm"
          onClick={() => {
            t.action!.run();
            onDismiss(t.id);
          }}
        >
          {t.action.label}
        </Button>
      )}
      <IconButton label="Dismiss" onClick={() => onDismiss(t.id)}>
        <Icon name="close" size={14} />
      </IconButton>
    </div>
  );
}

/** The app's toasts, bottom right above the status bar. App renders it once. */
export function Toasts({ items, onDismiss }: { items: Toast[]; onDismiss: (id: number) => void }) {
  return (
    <div className="ui-toasts">
      {items.map((t) => (
        <ToastItem key={t.id} toast={t} onDismiss={onDismiss} />
      ))}
    </div>
  );
}
