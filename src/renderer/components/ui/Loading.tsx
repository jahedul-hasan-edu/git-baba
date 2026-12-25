import { useEffect, useState } from 'react';
import { Baba } from './Baba';

interface LoadingProps {
  /** What is going on, when that says something useful: "Reading history", not "Loading". */
  label?: string;
  /** md: a page or a panel. sm: a card, or a part of a dialog. */
  size?: 'sm' | 'md';
  /** The only thing in its page or panel: Baba stands in the middle of the full height. */
  fill?: boolean;
}

/**
 * The first load of a page, a panel or a dialog: Baba, and one line about what is going on. Nothing shows for the
 * first 200ms, so quick loads don't flash. In a button or a line of text use Spinner.
 */
export function Loading({ label, size = 'md', fill }: LoadingProps) {
  return (
    <div className={`ui-loading ui-loading-${size} ${fill ? 'ui-loading-fill' : ''}`} aria-busy="true">
      <Baba size={size === 'sm' ? 56 : 88} />
      <div className="ui-loading-text">
        <span role="status" aria-label={label ? undefined : 'Loading'}>
          {label}
        </span>
        <Seconds />
      </div>
    </div>
  );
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
