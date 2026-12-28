import { useRef, useState } from 'react';
import { loadShells, repoBusy, repoTerms, toggleTerminal, useTerminals } from '../../services/terminals';
import { Icon } from '../ui/Icon';
import { ShellMenu } from './ShellMenu';

/** In the status bar: without a terminal it offers the shells, with one it shows or hides the panel. Selected while any is open. */
export function TerminalButton({ repoId }: { repoId: string }) {
  const s = useTerminals();
  const running = repoBusy(s, repoId);
  const any = repoTerms(s, repoId).tabs.length > 0;
  const button = useRef<HTMLButtonElement>(null);
  const [open, setOpen] = useState(false);

  const click = () => {
    if (open) setOpen(false);
    else if (any) toggleTerminal();
    else void loadShells().then(setOpen);
  };

  return (
    <>
      <button
        ref={button}
        className="ft-item"
        onClick={click}
        title={running ? 'Terminal (running)' : 'Terminal'}
        aria-label="Terminal"
        aria-pressed={any}
        aria-haspopup={any ? undefined : 'menu'}
        aria-expanded={any ? s.mode !== 'closed' : open}
      >
        <span className={`term-tab-ic ${running ? 'run' : ''}`}>
          <Icon name="terminal" size={14} />
        </span>
      </button>
      {open && <ShellMenu repoId={repoId} from={button} onClose={() => setOpen(false)} />}
    </>
  );
}
