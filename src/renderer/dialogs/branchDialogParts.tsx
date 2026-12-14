import type { ReactNode } from 'react';
import { Modal } from '../components/Modal';
import { CONFIGURED, type AuthSelection } from '../services/configuredAuth';

/** Branch operations sign in with the repository's configured sign-in. */
export function useAuthState() {
  return { auth: CONFIGURED, resetAuth: () => undefined };
}

export function Footer({ auth, busy, disabled, label, busyLabel, onCancel, onRun, danger }: { auth: AuthSelection; busy: boolean; disabled: boolean; label: string; busyLabel: string; onCancel: () => void; onRun: () => void; danger?: boolean }) {
  return (
    <>
      <span className="grow" />
      <button className="btn cancel" onClick={onCancel} disabled={busy}>
        Cancel
      </button>
      <button className={`btn ${danger ? 'danger solid' : 'primary'}`} onClick={onRun} disabled={disabled || !auth.input || busy}>
        {busy ? busyLabel : label}
      </button>
    </>
  );
}

export function Result({ title, ok, children, onDone }: { title: string; ok: boolean; children: ReactNode; onDone: () => void }) {
  return (
    <Modal title={title} icon={ok ? '✓' : '⚠'} size="narrow" onClose={onDone} footer={<button className="btn primary" onClick={onDone}>Done</button>}>
      {children}
    </Modal>
  );
}
