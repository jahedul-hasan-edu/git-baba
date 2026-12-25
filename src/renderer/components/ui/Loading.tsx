import { useEffect, useLayoutEffect, useState } from 'react';
import { useTask } from '../../services/loader';
import { Baba } from './Baba';
import { useDialog, type Dialog } from './dialog';

interface LoadingProps {
  /** What is going on, when that says something useful: "Reading history", not "Loading". */
  label?: string;
  /** md: a page or a panel. sm: a card. */
  size?: 'sm' | 'md';
  /** The only thing in its page or panel: Baba stands in the middle of the full height. */
  fill?: boolean;
}

/**
 * The first load of a page or a panel: Baba, and one line about what is going on. Nothing shows for the first 200ms,
 * so quick loads don't flash. In a button or a line of text use Spinner.
 *
 * Baba never shows in a dialog. A dialog opens once its first load is done, with Baba in the middle of the app until
 * then; a part of it that loads later shows only the line of text.
 */
export function Loading({ label, size = 'md', fill }: LoadingProps) {
  const dialog = useDialog();
  const [opening] = useState(() => !!dialog && !dialog.shown());
  if (dialog && opening) return <OpeningDialog dialog={dialog} label={label} />;
  return (
    <div className={`ui-loading ui-loading-${size} ${fill ? 'ui-loading-fill' : ''}`} aria-busy="true">
      {!dialog && <Baba size={size === 'sm' ? 56 : 88} />}
      <div className="ui-loading-text">
        <span role="status" aria-label={label ? undefined : 'Loading'}>
          {label ?? (dialog && 'Loading…')}
        </span>
        <Seconds />
      </div>
    </div>
  );
}

/** Keeps the dialog out of sight while its first load runs, and has Baba say so in the middle of the app. */
function OpeningDialog({ dialog, label }: { dialog: Dialog; label?: string }) {
  useLayoutEffect(() => dialog.hold(), [dialog]);
  useTask({ text: label, dialog: true });
  return null;
}

/** From this many seconds on, the time so far shows. */
const SLOW_S = 4;

/** The seconds so far, once it takes long. Keep it outside the status text, so it isn't read out every second. */
export function Seconds() {
  const [s, setS] = useState(0);
  useEffect(() => {
    const id = window.setInterval(() => setS((v) => v + 1), 1000);
    return () => window.clearInterval(id);
  }, []);
  return s >= SLOW_S ? (
    <span className="ui-seconds" aria-hidden>
      {s}s
    </span>
  ) : null;
}
