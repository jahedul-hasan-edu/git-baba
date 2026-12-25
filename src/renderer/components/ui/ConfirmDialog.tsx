import { useState, type ReactNode } from 'react';
import type { FriendlyError } from '../../../shared/types';
import { toFriendly } from '../../services/api';
import { ErrorPanel } from '../ErrorPanel';
import { Button } from './Button';
import { Modal } from './Modal';
import { Notice } from './Notice';

interface Props {
  title: string;
  /** What the operation does. */
  explanation?: ReactNode;
  /** What will change / be lost. */
  impact: ReactNode;
  affected?: string[];
  confirmLabel: string;
  /** What is going on while it runs, in a few words: "Deleting the token". */
  working?: string;
  danger?: boolean;
  /** Require typing a word to confirm very destructive actions. */
  typeToConfirm?: string;
  onConfirm: () => void | Promise<void>;
  onCancel: () => void;
  onReview?: () => void;
}

/** What happens, what it touches, then what is lost right above the buttons. Focus starts on Cancel. */
export function ConfirmDialog({ title, explanation, impact, affected, confirmLabel, working, danger, typeToConfirm, onConfirm, onCancel, onReview }: Props) {
  const [typed, setTyped] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<FriendlyError | null>(null);
  const blocked = !!typeToConfirm && typed !== typeToConfirm;
  const confirm = async () => {
    setBusy(true);
    setError(null);
    try {
      await onConfirm();
    } catch (err) {
      setError(toFriendly(err));
    } finally {
      setBusy(false);
    }
  };
  return (
    <Modal
      title={title}
      onClose={onCancel}
      size="sm"
      alert
      busy={busy}
      working={working}
      footer={
        <>
          <Button onClick={onCancel} disabled={busy}>
            Cancel
          </Button>
          {onReview && (
            <Button onClick={onReview} disabled={busy}>
              Review changes
            </Button>
          )}
          <Button variant={danger ? 'danger' : 'main'} solid={danger} onClick={() => void confirm()} disabled={blocked} busy={busy}>
            {confirmLabel}
          </Button>
        </>
      }
    >
      <div className="ui-stack">
        {error && <ErrorPanel error={error} />}
        {explanation && <div>{explanation}</div>}
        {affected && affected.length > 0 && (
          <div className="ui-affected" tabIndex={0} aria-label={`Affected files: ${affected.length}`}>
            {affected.map((f) => (
              <div key={f}>{f}</div>
            ))}
          </div>
        )}
        <Notice tone={danger ? 'danger' : 'info'}>{impact}</Notice>
        {typeToConfirm && (
          <div className="field">
            <label htmlFor="type-to-confirm">
              Type <code>{typeToConfirm}</code> to confirm
            </label>
            <input id="type-to-confirm" value={typed} onChange={(e) => setTyped(e.target.value)} autoFocus spellCheck={false} autoComplete="off" />
          </div>
        )}
      </div>
    </Modal>
  );
}
