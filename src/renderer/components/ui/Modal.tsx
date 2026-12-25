import { createPortal } from 'react-dom';
import { useId, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { useDialogsAside, useTask, type Task } from '../../services/loader';
import { BabaMini } from './Baba';
import { Button, IconButton } from './Button';
import { DialogContext, useDialog } from './dialog';
import { Icon } from './Icon';
import { useTopLayer } from './useTopLayer';

/** Closes the dialog this component is rendered in (null outside a dialog). */
export function useEnclosingModalClose(): (() => void) | null {
  return useDialog()?.close ?? null;
}

interface Props {
  title: ReactNode;
  icon?: ReactNode;
  onClose: () => void;
  footer?: ReactNode;
  /** sm: confirmations and short forms. md: normal forms. lg: lists with details. full: diffs and history. */
  size?: 'sm' | 'md' | 'lg' | 'full';
  children: ReactNode;
  /** The content fills the dialog edge to edge and scrolls itself. It opens at once, and its parts load inside it. */
  flush?: boolean;
  /** A question about something that can't be undone: focus starts on Cancel. */
  alert?: boolean;
  /** Something was typed: Escape and × ask before throwing it away. */
  dirty?: boolean;
  /** Its action runs. The dialog steps aside and Baba stands in the middle of the app; if the action fails, the dialog is back with everything typed in it. */
  busy?: boolean;
  /** With `busy`: what is going on, in a few words, such as "Merging feature/login into main". */
  working?: string;
  /** With `busy`: real progress from 0 to 1, when it is known. */
  progress?: number;
  /** With `busy`: the action can be stopped. */
  stop?: Task['stop'];
  /** It waits for something the user does elsewhere: it stays on screen but can't be closed. */
  locked?: boolean;
}

const FIELD = 'input:not(:disabled):not([type="hidden"]):not([readonly]), select:not(:disabled), textarea:not(:disabled):not([readonly])';

export function Modal({ title, icon, onClose, footer, size = 'md', children, flush, alert, dirty, busy, working, progress, stop, locked }: Props) {
  const box = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const [asking, setAsking] = useState(false);
  const typingIn = useRef<Element | null>(null);
  const keepEditing = () => {
    setAsking(false);
    if (typingIn.current instanceof HTMLElement) typingIn.current.focus();
  };

  const close = () => {
    if (locked || busy) return;
    if (asking) keepEditing();
    else if (dirty) {
      typingIn.current = document.activeElement;
      setAsking(true);
    } else onClose();
  };
  useTopLayer(true, close, box, { modal: true });

  useTask(busy ? { text: working, progress, stop, dialog: true } : null);

  // Out of sight during its first load, and while Baba speaks for a dialog. It stays mounted, so nothing typed is lost.
  const loads = useRef(0);
  const shown = useRef(!!flush);
  const [loading, setLoading] = useState(false);
  const aside = useDialogsAside() || loading || (!!busy && !shown.current); // the last: it opened with its action running already
  const closing = useRef(onClose);
  closing.current = onClose;
  const dialog = useMemo(
    () => ({
      close: () => closing.current(),
      shown: () => shown.current,
      hold: () => {
        loads.current++;
        setLoading(true);
        return () => {
          if (--loads.current === 0) setLoading(false);
        };
      },
    }),
    [],
  );

  const opened = useRef(false);
  const focused = useRef<HTMLElement | null>(null);
  const noteFocus = () => {
    const at = document.activeElement as HTMLElement | null;
    if (box.current?.contains(at)) focused.current = at;
    return at;
  };
  // Noted when the action starts: its button is disabled then, and soon loses the focus.
  useLayoutEffect(() => {
    if (busy) noteFocus();
  }, [busy]);
  useLayoutEffect(() => {
    const el = box.current;
    if (!el) return;
    const at = noteFocus();
    if (aside || loads.current > 0) {
      // No key reaches the button that was clicked, here or on the page.
      at?.blur();
      return;
    }
    const first = !opened.current;
    opened.current = shown.current = true;
    // An autoFocus field inside has already taken it, or a dialog over this one has it back.
    if (el.contains(at) || (!first && at && at !== document.body)) return;
    const back = focused.current?.isConnected && !focused.current.matches(':disabled') ? focused.current : null;
    const start = back ?? el.querySelector<HTMLElement>(alert ? '.modal-footer button:not(:disabled)' : `.modal-body :is(${FIELD})`);
    (start ?? el).focus({ preventScroll: true });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [aside]);

  return createPortal(
    <DialogContext.Provider value={dialog}>
      <div className={`modal-backdrop ${aside ? 'aside' : ''}`}>
        <div ref={box} className={`modal modal-${size}`} role={alert ? 'alertdialog' : 'dialog'} aria-modal="true" aria-labelledby={titleId} tabIndex={-1}>
          <div className="modal-header">
            {icon && <span aria-hidden>{icon}</span>}
            <h2 id={titleId}>{title}</h2>
            <IconButton label="Close" onClick={close} disabled={locked || busy}>
              <Icon name="close" size={14} />
            </IconButton>
          </div>
          <div className={`modal-body ${flush ? 'modal-flush' : ''}`}>{children}</div>
          {asking ? (
            <div className="modal-footer" role="alert">
              <span className="grow">Discard what you typed?</span>
              <Button autoFocus onClick={keepEditing}>
                Keep editing
              </Button>
              <Button variant="danger" solid onClick={onClose}>
                Discard
              </Button>
            </div>
          ) : (
            footer && <div className="modal-footer">{footer}</div>
          )}
        </div>
      </div>
    </DialogContext.Provider>,
    document.body,
  );
}

/** Something small is loading, in a line of text; in a dialog only the text shows. For a page or a panel use Loading. */
export function Spinner({ label }: { label?: string }) {
  const dialog = useDialog();
  return (
    <span className="row muted">
      {!dialog && <BabaMini />} {label ?? (dialog && 'Loading…')}
    </span>
  );
}
