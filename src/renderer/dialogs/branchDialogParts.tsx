import type { ReactNode } from 'react';
import { Button } from '../components/ui/Button';
import { Modal } from '../components/ui/Modal';
import { CONFIGURED, type AuthSelection } from '../services/configuredAuth';
import { Icon } from '../components/ui/Icon';

/** Branch operations sign in with the repository's configured sign-in. */
export function useAuthState() {
  return { auth: CONFIGURED, resetAuth: () => undefined };
}

export function Footer({ auth, busy, disabled, label, onCancel, onRun, danger }: { auth: AuthSelection; busy: boolean; disabled: boolean; label: string; onCancel: () => void; onRun: () => void; danger?: boolean }) {
  return (
    <>
      <span className="grow" />
      <Button onClick={onCancel} disabled={busy}>
        Cancel
      </Button>
      <Button variant={danger ? 'danger' : 'main'} solid={danger} busy={busy} onClick={onRun} disabled={disabled || !auth.input}>
        {label}
      </Button>
    </>
  );
}

export function Result({ title, ok, children, onDone }: { title: string; ok: boolean; children: ReactNode; onDone: () => void }) {
  return (
    <Modal title={title} icon={ok ? <Icon name="ok" /> : <Icon name="warn" />} size="sm" onClose={onDone} footer={<button className="btn primary" onClick={onDone}>Done</button>}>
      {children}
    </Modal>
  );
}
