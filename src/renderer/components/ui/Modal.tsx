import { createPortal } from 'react-dom';
import { createContext, useContext, useEffect, useId, useRef, useState, type ReactNode } from 'react';
import { BabaMini } from './Baba';
import { Button, IconButton } from './Button';
import { Icon } from './Icon';
import { useTopLayer } from './useTopLayer';

const ModalCloseContext = createContext<(() => void) | null>(null);

/** Closes the dialog this component is rendered in (null outside a dialog). */
export function useEnclosingModalClose(): (() => void) | null {
  return useContext(ModalCloseContext);
}

interface Props {
  title: ReactNode;
  icon?: ReactNode;
  onClose: () => void;
  footer?: ReactNode;
  /** sm: confirmations and short forms. md: normal forms. lg: lists with details. full: diffs and history. */
  size?: 'sm' | 'md' | 'lg' | 'full';
  children: ReactNode;
  /** The content fills the dialog edge to edge and scrolls itself. */
  flush?: boolean;
  /** A question about something that can't be undone: focus starts on Cancel. */
  alert?: boolean;
  /** Something was typed: Escape and × ask before throwing it away. */
  dirty?: boolean;
  /** An operation is running: the dialog can't be closed. */
  locked?: boolean;
  /** While set, an animated "working" overlay covers the dialog body (see `Working`). */
  working?: ReactNode;
}

const FIELD = 'input:not(:disabled):not([type="hidden"]):not([readonly]), select:not(:disabled), textarea:not(:disabled):not([readonly])';

export function Modal({ title, icon, onClose, footer, size = 'md', children, flush, alert, dirty, locked, working }: Props) {
  const box = useRef<HTMLDivElement>(null);
  const titleId = useId();
  const [asking, setAsking] = useState(false);
  const typingIn = useRef<Element | null>(null);
  const keepEditing = () => {
    setAsking(false);
    if (typingIn.current instanceof HTMLElement) typingIn.current.focus();
  };

  const close = () => {
    if (locked) return;
    if (asking) keepEditing();
    else if (dirty) {
      typingIn.current = document.activeElement;
      setAsking(true);
    } else onClose();
  };
  useTopLayer(true, close, box, { modal: true });

  useEffect(() => {
    const el = box.current;
    // An autoFocus field inside has already taken it.
    if (!el || el.contains(document.activeElement)) return;
    const start = el.querySelector<HTMLElement>(alert ? '.modal-footer button:not(:disabled)' : `.modal-body :is(${FIELD})`);
    (start ?? el).focus({ preventScroll: true });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  return createPortal(
    <div className="modal-backdrop">
      <div ref={box} className={`modal modal-${size}`} role={alert ? 'alertdialog' : 'dialog'} aria-modal="true" aria-labelledby={titleId} tabIndex={-1}>
        <div className="modal-header">
          {icon && <span aria-hidden>{icon}</span>}
          <h2 id={titleId}>{title}</h2>
          <IconButton label="Close" onClick={close} disabled={locked}>
            <Icon name="close" size={14} />
          </IconButton>
        </div>
        <div className={`modal-body ${flush ? 'modal-flush' : ''} ${working ? 'is-working' : ''}`}>
          <ModalCloseContext.Provider value={onClose}>{children}</ModalCloseContext.Provider>
          {working && <div className="modal-working">{working}</div>}
        </div>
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
    </div>,
    document.body,
  );
}

/** Something small is loading, in a line of text. For a page, a panel or a dialog use Loading. */
export function Spinner({ label }: { label?: string }) {
  return (
    <span className="row muted">
      <BabaMini /> {label}
    </span>
  );
}

/**
 * The animated "in progress" scene shown over a dialog while Git works: two ends joined by a wire with
 * packets travelling along it, and one short line of what is happening.
 */
export function Working({ from, to, label, icon = <Icon name="up" /> }: { from?: ReactNode; to?: ReactNode; label: ReactNode; icon?: ReactNode }) {
  return (
    <div className="wk" role="status" aria-live="polite">
      <div className="wk-scene">
        {from != null && <span className="wk-end">{from}</span>}
        <span className="wk-wire">
          <i />
          <i />
          <i />
          <span className="wk-orb">{icon}</span>
        </span>
        {to != null && <span className="wk-end to">{to}</span>}
      </div>
      <div className="wk-label">{label}</div>
    </div>
  );
}
