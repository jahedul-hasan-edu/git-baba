import { useEffect, useRef } from 'react';
import { useApp, type ToastAction } from '../state/AppState';

/** A finished operation: a success snackbar (with an optional follow-up) instead of a result window. */
export function DoneToast({ text, action, onDone }: { text: string; action?: ToastAction; onDone: () => void }) {
  const { toast } = useApp();
  const ran = useRef(false);
  useEffect(() => {
    if (ran.current) return;
    ran.current = true;
    toast(text, 'success', action);
    onDone();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  return null;
}
