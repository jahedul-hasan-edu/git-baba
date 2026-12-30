import { useEffect, useState } from 'react';
import type { UpdateCheck } from '../../shared/api';
import { call } from '../services/api';
import { useApp } from '../state/AppState';
import { Hourglass } from './Hourglass';
import { Button } from './ui/Button';
import { Icon } from './ui/Icon';
import { Loading } from './ui/Loading';
import { Modal } from './ui/Modal';

/** Is there a newer version? With `found`, an answer the app already has, it opens with that and doesn't ask again. */
export function UpdateDialog({ found, onClose }: { found?: UpdateCheck; onClose: () => void }) {
  const { info } = useApp();
  const [res, setRes] = useState<UpdateCheck | null>(found ?? null);
  const [busy, setBusy] = useState(false);
  const check = async () => {
    setBusy(true);
    try {
      setRes(await call('app:checkUpdate'));
    } catch {
      setRes({ current: info?.version ?? '', latest: null, url: null, notes: null, publishedAt: null, status: 'unknown', message: 'Could not check for updates.' });
    } finally {
      setBusy(false);
    }
  };
  useEffect(() => {
    if (!found) void check();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  return (
    <Modal
      title="Check for updates"
      icon={<Icon name="history" />}
      size="sm"
      onClose={onClose}
      busy={busy && !!res}
      working="Checking for updates"
      footer={
        <>
          <Button icon={<Hourglass />} onClick={() => void check()} disabled={busy}>
            Check again
          </Button>
          <span className="spacer" />
          <Button variant={res?.status === 'available' ? 'neutral' : 'main'} onClick={onClose}>
            Close
          </Button>
          {res?.status === 'available' && res.url && (
            <Button variant="main" onClick={() => void call('shell:openExternal', { url: res.url! })}>
              Get v{res.latest}
            </Button>
          )}
        </>
      }
    >
      {!res ? (
        <Loading size="sm" label="Checking for updates" />
      ) : (
        <div className={`up-hero ${res.status}`}>
          <span className="up-ico" aria-hidden>
            {res.status === 'available' ? <Icon name="up" size={14} /> : res.status === 'up-to-date' ? <Icon name="ok" size={14} /> : '?'}
          </span>
          <div>
            <strong>{res.status === 'available' ? `Version ${res.latest} is available` : res.status === 'up-to-date' ? 'You have the latest version' : 'Could not tell'}</strong>
            <div className="small muted">
              {res.message ?? `You are on v${res.current ?? info?.version ?? '…'}${res.latest ? ` · newest is v${res.latest}` : ''}${res.publishedAt ? ` (${new Date(res.publishedAt).toLocaleDateString()})` : ''}.`}
            </div>
          </div>
        </div>
      )}
      {res?.status === 'available' && res.notes && <pre className="up-notes">{res.notes}</pre>}
    </Modal>
  );
}
