import { useCallback, useState, type ReactNode } from 'react';
import type { ApiAuthInput } from '../../../shared/github';
import type { FriendlyError } from '../../../shared/types';
import { call, toFriendly } from '../../services/api';
import { ErrorPanel } from '../ErrorPanel';
import { Button } from '../ui/Button';
import { Modal } from '../ui/Modal';
import { ApiAuthPicker } from './ApiAuthPicker';
import { Notice } from '../ui/Notice';

interface Props {
  title: string;
  icon?: ReactNode;
  /** What will happen, shown above the authentication. */
  children?: ReactNode;
  /** Shown as a warning banner. */
  impact?: ReactNode;
  danger?: boolean;
  confirmLabel: string;
  /** What is going on while it runs, in a few words: "Deleting the key". */
  working?: string;
  /** Repository the credential is for ('' for account-wide operations). */
  repoId: string;
  needs: string;
  methods?: ApiAuthInput['method'][];
  /** When set, the user must type this text exactly before confirming. */
  typeToConfirm?: string;
  /** Extra precondition from the caller's own fields. */
  ready?: boolean;
  onClose: () => void;
  onConfirm: (auth: ApiAuthInput) => Promise<void>;
}

/**
 * Every sensitive change goes through this: what happens → impact → authenticate for this one operation
 * (like a push) → optional typed confirmation → act. Errors stay in the dialog so the user can fix and retry.
 */
export function SecureActionDialog({ title, icon, children, impact, danger, confirmLabel, working, repoId, needs, methods, typeToConfirm, ready = true, onClose, onConfirm }: Props) {
  const [auth, setAuth] = useState<{ input: ApiAuthInput | null; summary: string }>({ input: null, summary: '' });
  const onAuth = useCallback((input: ApiAuthInput | null, summary: string) => setAuth({ input, summary }), []);
  const [typed, setTyped] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<FriendlyError | null>(null);
  const typedOk = !typeToConfirm || typed === typeToConfirm;

  const go = async () => {
    if (!auth.input) return;
    setBusy(true);
    setError(null);
    try {
      await onConfirm(auth.input);
      onClose();
    } catch (err) {
      setError(toFriendly(err));
    } finally {
      setBusy(false);
    }
  };

  return (
    <Modal
      title={title}
      icon={icon}
      size="sm"
      alert={danger}
      onClose={onClose}
      busy={busy}
      working={working}
      footer={
        <>
          <span className="small muted grow">{auth.summary ? `As ${auth.summary}` : 'Choose how to authenticate'}</span>
          <Button onClick={onClose} disabled={busy}>
            Cancel
          </Button>
          <Button variant={danger ? 'danger' : 'main'} solid={danger} busy={busy} disabled={!auth.input || !typedOk || !ready} onClick={() => void go()}>
            {confirmLabel}
          </Button>
        </>
      }
    >
      {error && <ErrorPanel error={error} />}
      {children}
      <h4 style={{ margin: '14px 0 8px' }}>Authenticate this change</h4>
      <ApiAuthPicker repoId={repoId} purpose={title.toLowerCase()} needs={needs} methods={methods} onChange={onAuth} />
      {typeToConfirm && (
        <div className={`field mt ${typed && !typedOk ? 'invalid' : ''}`}>
          <label>
            Type <strong className="mono">{typeToConfirm}</strong> to confirm
          </label>
          <input autoFocus value={typed} onChange={(e) => setTyped(e.target.value)} spellCheck={false} autoComplete="off" />
        </div>
      )}
      {impact && <Notice tone={danger ? 'danger' : 'warn'}>{impact}</Notice>}
    </Modal>
  );
}

export const openExternal = (url: string) => void call('shell:openExternal', { url }).catch(() => undefined);
