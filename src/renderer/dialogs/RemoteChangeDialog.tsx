import { useEffect, useState, type ReactNode } from 'react';
import type { FriendlyError, RemoteChangeCheck } from '../../shared/types';
import { ErrorPanel } from '../components/ErrorPanel';
import { Modal, Spinner } from '../components/ui/Modal';
import { call, toFriendly } from '../services/api';
import { useApp } from '../state/AppState';
import { Button } from '../components/ui/Button';
import { Icon } from '../components/ui/Icon';

type End = NonNullable<RemoteChangeCheck['from']>;
type Check = RemoteChangeCheck['checks'][number];

const LEVEL_ICON: Record<Check['level'], ReactNode> = { ok: <Icon name="ok" />, info: <Icon name="info" />, warn: <Icon name="warn" />, error: <Icon name="close" /> };

/** Short chip labels for the checks; the full sentence stays in the tooltip. */
function chipLabel(c: Check): string {
  const t = c.title;
  if (t === 'Valid remote URL') return 'Valid URL';
  if (t === 'A different repository') return 'Different repository';
  if (t.startsWith('Could not reach')) return 'Not reachable';
  if (t === 'The linked GitHub App will be unlinked') return 'App unlinked';
  if (t === 'Not a GitHub remote') return 'Not GitHub';
  return t;
}

/** A URL split around owner/repo, so the part that changes can be marked. */
function split(e: End | null | undefined, url: string) {
  if (e?.owner && e.repo) {
    const key = `${e.owner}/${e.repo}`;
    const i = url.toLowerCase().lastIndexOf(key.toLowerCase());
    if (i >= 0) return { pre: url.slice(0, i), owner: url.slice(i, i + e.owner.length), repo: url.slice(i + e.owner.length + 1, i + key.length), post: url.slice(i + key.length) };
  }
  return null;
}

const same = (a?: string | null, b?: string | null) => (a ?? '').toLowerCase() === (b ?? '').toLowerCase();

/** What the change does, in a few words, for the footer. */
function summary(c: RemoteChangeCheck): string {
  if (c.unchanged) return 'No change';
  const f = c.from;
  if (!f) return '';
  const parts: string[] = [];
  if (!same(f.host, c.to.host)) parts.push('Host');
  if (!same(f.owner, c.to.owner)) parts.push('Owner');
  if (!same(f.repo, c.to.repo)) parts.push('Repository');
  if (!parts.length && f.protocol !== c.to.protocol) return `${f.protocol.toUpperCase()} → ${c.to.protocol.toUpperCase()}`;
  if (!parts.length) return 'URL changes';
  return `${parts.join(' & ')} change${parts.length === 1 ? 's' : ''}`;
}

function UrlLine({ kind, end, url, other }: { kind: 'del' | 'add'; end: End | null | undefined; url: string; other: End | null | undefined }) {
  const p = split(end, url);
  const ownerChanged = !!other && !same(end?.owner, other.owner);
  const repoChanged = !!other && !same(end?.repo, other.repo);
  const mark = (changed: boolean) => (changed ? (kind === 'del' ? 'rc-gone' : 'rc-new') : '');
  return (
    <div className={`rc-line ${kind}`}>
      <span className="rc-sign">{kind === 'del' ? '−' : '+'}</span>
      {p ? (
        <span className="rc-url">
          <span className="rc-dim">{p.pre}</span>
          <span className={`rc-seg ${mark(ownerChanged)}`}>{p.owner}</span>
          <span className="rc-dim">/</span>
          <span className={`rc-seg ${mark(repoChanged)}`}>{p.repo}</span>
          <span className="rc-dim">{p.post}</span>
        </span>
      ) : (
        <span className={`rc-url ${kind === 'del' ? 'rc-gone' : ''}`}>{url}</span>
      )}
    </div>
  );
}

/**
 * Validates a remote change before it is saved: URL format, credentials in the URL, same or different
 * repository, protocol switch, account and GitHub App consequences, and whether the remote answers with
 * the current Git setup. Nothing changes until the user confirms.
 */
export function RemoteChangeDialog({ repoId, name, url: initialUrl, onClose, onSaved }: { repoId: string; name: string; url: string; onClose: () => void; onSaved: () => void }) {
  const { toast } = useApp();
  const [url, setUrl] = useState(initialUrl);
  const [check, setCheck] = useState<RemoteChangeCheck | null>(null);
  const [checking, setChecking] = useState(false);
  const [error, setError] = useState<FriendlyError | null>(null);
  const [busy, setBusy] = useState(false);

  // Checked as you type (debounced): nothing is saved until confirmed.
  const n = name;
  const u = url.trim();
  useEffect(() => {
    setCheck(null);
    setError(null);
    if (!n || !u) return setChecking(false);
    let live = true;
    setChecking(true);
    const t = window.setTimeout(() => {
      call('git:checkRemoteChange', { repoId, name: n, url: u })
        .then((c) => live && setCheck(c))
        .catch((err) => live && setError(toFriendly(err)))
        .finally(() => live && setChecking(false));
    }, 400);
    return () => {
      live = false;
      window.clearTimeout(t);
    };
  }, [repoId, n, u]);

  const save = async () => {
    setBusy(true);
    setError(null);
    try {
      await call('git:setRemote', { repoId, name: n, url: u });
      toast(`${n} now points to ${check?.to.owner ? `${check.to.owner}/${check.to.repo}` : u}`);
      onSaved();
    } catch (err) {
      setError(toFriendly(err));
    } finally {
      setBusy(false);
    }
  };

  const title = `Change ${name}`;
  const ready = !!check?.ok && !check.unchanged && !checking && !busy;

  return (
    <Modal
      title={title}
      icon={<Icon name="cloud" />}
      size="sm"
      onClose={onClose}
      busy={busy}
      working={`Saving ${name}`}
      footer={
        <>
          <span className="rc-sum grow">{check ? summary(check) : ''}</span>
          <button className="btn cancel" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <Button variant="main" busy={busy} disabled={!ready} onClick={() => void save()}>
            {title}
          </Button>
        </>
      }
    >
      <div className="rc-form">
        <input
          className="rc-input mono"
          value={url}
          onChange={(e) => setUrl(e.target.value)}
          onKeyDown={(e) => e.key === 'Enter' && ready && void save()}
          placeholder="https://… or git@…"
          spellCheck={false}
          autoFocus
          onFocus={(e) => e.currentTarget.select()}
          aria-label="Remote URL"
        />
      </div>
      {error && <ErrorPanel error={error} />}
      {check && !check.unchanged && (
        <div className="rc-diff">
          {check.from && <UrlLine kind="del" end={check.from} url={check.from.url} other={check.to} />}
          <UrlLine kind="add" end={check.to} url={check.to.url} other={check.from} />
        </div>
      )}
      {checking && <Spinner label="Checking…" />}
      {check && !checking && (
        <div className="rc-chips">
          {check.checks.map((c, i) => (
            <span key={i} className={`rc-chip ${c.level}`} title={`${c.title}\n${c.detail}`}>
              <span aria-hidden>{LEVEL_ICON[c.level]}</span> {chipLabel(c)}
            </span>
          ))}
        </div>
      )}
    </Modal>
  );
}
