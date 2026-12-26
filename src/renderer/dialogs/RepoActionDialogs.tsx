import { useEffect, useMemo, useState } from 'react';
import type { AuthContext, CommitDetails, FriendlyError, RepoContributor, RepoSummary, TagInfo } from '../../shared/types';
import { CONFIGURED } from '../services/configuredAuth';
import { ErrorPanel } from '../components/ErrorPanel';
import { FileDiffList } from '../components/FileDiffList';
import { Modal, Spinner } from '../components/ui/Modal';
import { call, toFriendly } from '../services/api';
import { shortDate, timeAgo } from '../services/format';

import { Select } from '../components/Select';
import { LoadError } from '../components/ui/LoadError';
import { Button } from '../components/ui/Button';
import { Segmented } from '../components/ui/Segmented';
import { Tabs } from '../components/ui/Tabs';
import { SearchField } from '../components/ui/SearchField';
import { EmptyState } from '../components/ui/EmptyState';
import { Avatar } from '../components/ui/Avatar';
import { Icon } from '../components/ui/Icon';
import { Loading } from '../components/ui/Loading';

/** Stable hue per name, so the same account keeps its colour. */
export function hueOf(s: string): number {
  let h = 0;
  for (let i = 0; i < s.length; i++) h = (h * 31 + s.charCodeAt(i)) % 360;
  return h;
}

// ---------------------------------------------------------------- duplicate

export function DuplicateRepoDialog({ repo, onClose, onDone }: { repo: RepoSummary; onClose: () => void; onDone: (r: RepoSummary) => void }) {
  const [name, setName] = useState(`${repo.name}-copy`);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<FriendlyError | null>(null);
  const parent = repo.path.replace(/[\\/][^\\/]+$/, '');
  const valid = /^[^<>:"/\\|?*]+$/.test(name) && !/[. ]$/.test(name) && name !== repo.name;

  const run = async () => {
    setBusy(true);
    setError(null);
    try {
      onDone(await call('repo:duplicate', { repoId: repo.id, name: name.trim() }));
    } catch (err) {
      setError(toFriendly(err));
      setBusy(false);
    }
  };

  return (
    <Modal
      title="Duplicate repository"
      icon={<Icon name="copy" />}
      size="sm"
      onClose={onClose}
      busy={busy}
      working={`Duplicating ${repo.name}`}
      footer={
        <>
          <button className="btn cancel" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <Button variant="main" busy={busy} onClick={run} disabled={!valid}>
            Duplicate
          </Button>
        </>
      }
    >
      <p>
        Creates an independent local copy of <strong>{repo.name}</strong> with its full history and branches. The copy keeps the same remote, and nothing is sent to the network.
      </p>
      <label className="field">
        <span>New name</span>
        <input autoFocus value={name} onChange={(e) => setName(e.target.value)} onKeyDown={(e) => e.key === 'Enter' && valid && !busy && run()} />
      </label>
      <div className="small muted ellipsis" title={`${parent}\\${name}`}>
        <Icon name="folder" size={14} /> {parent}\{name || '…'}
      </div>
      {error && <ErrorPanel error={error} />}
    </Modal>
  );
}

// ---------------------------------------------------------------- contributors

type ContributorFilter = 'all' | 'joined' | 'active' | 'left';

export function ContributorsDialog({ repo, onClose }: { repo: RepoSummary; onClose: () => void }) {
  const [list, setList] = useState<RepoContributor[] | null>(null);
  const [error, setError] = useState<FriendlyError | null>(null);
  const [filter, setFilter] = useState<ContributorFilter>('all');
  const [q, setQ] = useState('');

  useEffect(() => {
    call('repo:contributors', { repoId: repo.id })
      .then(setList)
      .catch((err) => setError(toFriendly(err)));
  }, [repo.id]);

  const counts = useMemo(() => {
    const c = { all: 0, joined: 0, active: 0, left: 0 };
    for (const x of list ?? []) {
      c.all++;
      c[x.status]++;
    }
    return c;
  }, [list]);

  const shown = useMemo(() => {
    const term = q.trim().toLowerCase();
    return (list ?? []).filter((c) => (filter === 'all' || c.status === filter) && (!term || `${c.name} ${c.email}`.toLowerCase().includes(term)));
  }, [list, filter, q]);
  const max = Math.max(1, ...(list ?? []).map((c) => c.commits));

  const label: Record<ContributorFilter, string> = { all: 'All', joined: 'Joined', active: 'Active', left: 'Removed' };

  return (
    <Modal title={`Contributors · ${repo.name}`} icon={<Icon name="users" />} onClose={onClose} footer={<button className="btn" onClick={onClose}>Close</button>}>
      <div className="row" style={{ gap: 8, marginBottom: 10, flexWrap: 'wrap' }}>
        <Segmented
          label="Contributors to show"
          value={filter}
          onChange={setFilter}
          options={(Object.keys(label) as ContributorFilter[]).map((k) => ({
            value: k,
            label: (
              <>
                {label[k]} <span className="muted">{counts[k]}</span>
              </>
            ),
          }))}
        />
        <SearchField className="grow" value={q} onChange={setQ} placeholder="Filter by name or email…" />
      </div>
      <div className="small muted" style={{ marginBottom: 8 }}>
        From local history (all branches). <b>Joined</b>: first commit in the last 30 days · <b>Removed</b>: no commits for 90+ days.
      </div>
      {error && <ErrorPanel error={error} />}
      {!list && !error && <Loading size="sm" label="Reading history" />}
      {list && shown.length === 0 && <div className="muted small">No contributors match.</div>}
      <div className="contrib-list">
        {shown.map((c) => (
          <div key={c.email} className="contrib-row">
            <Avatar name={c.name} />
            <div className="grow" style={{ minWidth: 0 }}>
              <div className="row" style={{ gap: 6 }}>
                <strong className="ellipsis">{c.name}</strong>
                <span className={`badge ${c.status === 'joined' ? 'ok' : c.status === 'left' ? 'danger' : 'info'}`}>{c.status === 'left' ? 'removed' : c.status}</span>
              </div>
              <div className="small muted ellipsis">
                {c.email} · since {shortDate(c.firstCommit)} · last {timeAgo(c.lastCommit)}
              </div>
              <div className="contrib-bar">
                <span style={{ width: `${(c.commits / max) * 100}%` }} />
              </div>
            </div>
            <div className="contrib-count">
              {c.commits}
              <span className="small muted"> commits</span>
            </div>
          </div>
        ))}
      </div>
    </Modal>
  );
}

// ---------------------------------------------------------------- last commit

function CommitView({ repoId, hash, banner }: { repoId: string; hash: string; banner?: React.ReactNode }) {
  const [commit, setCommit] = useState<CommitDetails | null>(null);
  const [error, setError] = useState<FriendlyError | null>(null);

  useEffect(() => {
    let live = true;
    setCommit(null);
    setError(null);
    call('graph:commit', { repoId, hash })
      .then((c) => live && setCommit(c))
      .catch((err) => live && setError(toFriendly(err)));
    return () => {
      live = false;
    };
  }, [repoId, hash]);

  if (error) return <ErrorPanel error={error} />;
  if (!commit) return <Loading size="sm" />;
  return (
    <>
      {banner}
      <div className="last-commit-hero">
        <Avatar name={commit.author} size={40} />
        <div className="grow" style={{ minWidth: 0 }}>
          <div style={{ fontWeight: 'var(--fw-semibold)', fontSize: 'var(--fs-sm)' }}>{commit.subject}</div>
          <div className="small muted">
            <strong style={{ color: 'var(--text-2)' }}>{commit.author}</strong> &lt;{commit.email}&gt; committed {timeAgo(commit.date)} · {shortDate(commit.date)}
          </div>
          {commit.body && <pre className="last-commit-body">{commit.body}</pre>}
        </div>
        <div style={{ display: 'flex', flexDirection: 'column', alignItems: 'flex-end', gap: 4 }}>
          <code className="pill">{commit.shortHash}</code>
          <span className="small">
            <span style={{ color: 'var(--ok)' }}>+{commit.additions}</span> <span style={{ color: 'var(--danger)' }}>−{commit.deletions}</span> · {commit.files.length} file(s)
          </span>
        </div>
      </div>
      <FileDiffList repoId={repoId} files={commit.files} diffs={commit.diffs} atCommit={commit.hash} search="" />
    </>
  );
}

/** "Last commit & tag": two tabs — the commit at HEAD, and the most recently created tag (others selectable). */
export function LastCommitDialog({ repo, onClose }: { repo: RepoSummary; onClose: () => void }) {
  const [tab, setTab] = useState<'commit' | 'tag'>('commit');
  const [head, setHead] = useState<string | null | undefined>(undefined); // undefined = loading, null = no commits
  const [tags, setTags] = useState<TagInfo[] | null>(null);
  const [tagName, setTagName] = useState<string | null>(null);
  const [error, setError] = useState<FriendlyError | null>(null);
  const [tagsError, setTagsError] = useState<unknown>(null);
  const [attempt, setAttempt] = useState(0);

  useEffect(() => {
    setError(null);
    setTagsError(null);
    call('git:status', { repoId: repo.id })
      .then((st) => setHead(st.headOid ?? null))
      .catch((err) => setError(toFriendly(err)));
    call('graph:recentTags', { repoId: repo.id, limit: 30 })
      .then((t) => {
        setTags(t);
        setTagName(t[0]?.name ?? null);
      })
      .catch(setTagsError);
  }, [repo.id, attempt]);

  const tag = tags?.find((t) => t.name === tagName) ?? null;

  return (
    <Modal title={`Last commit & tag · ${repo.name}`} icon={<Icon name="commit" />} size="lg" onClose={onClose} footer={<button className="btn" onClick={onClose}>Close</button>}>
      <Tabs
        className="mb"
        label="Last commit and tag"
        value={tab}
        onChange={setTab}
        items={[
          { id: 'commit', label: <><Icon name="commit" size={14} /> Last commit</> },
          { id: 'tag', label: <><Icon name="tag" size={14} /> Last tag{tags && tags.length > 0 ? ` · ${tags[0].name}` : ''}</> },
        ]}
      />

      {error && <ErrorPanel error={error} />}

      {tab === 'commit' && (
        <>
          {head === undefined && !error && <Loading size="sm" />}
          {head === null && <EmptyState small>This repository has no commits yet.</EmptyState>}
          {head && <CommitView repoId={repo.id} hash={head} />}
        </>
      )}

      {tab === 'tag' && (
        <>
          {!!tagsError && <LoadError what="the tags" error={tagsError} onRetry={() => setAttempt((n) => n + 1)} />}
          {tags === null && !tagsError && <Loading size="sm" label="Reading the tags" />}
          {tags && tags.length === 0 && <EmptyState small>This repository has no tags yet.</EmptyState>}
          {tags && tag && (
            <CommitView
              repoId={repo.id}
              hash={tag.commit}
              banner={
                <div className="tag-banner">
                  <span className="ref-badge tag"><Icon name="tag" size={14} /> {tag.name}</span>
                  <div className="grow small" style={{ minWidth: 0 }}>
                    {tag.annotated ? 'Annotated tag' : 'Lightweight tag'}
                    {tag.tagger ? ` by ${tag.tagger}` : ''}
                    {tag.date ? ` · ${timeAgo(tag.date)} (${shortDate(tag.date)})` : ''}
                    {tag.message && <div className="muted ellipsis">{tag.message}</div>}
                  </div>
                  {tags.length > 1 && (
                    <Select kind="tag" value={tag.name} onChange={(e) => setTagName(e.target.value)} aria-label="Choose a tag" style={{ width: 'auto', maxWidth: 220 }}>
                      {tags.map((t, i) => (
                        <option key={t.name} value={t.name}>
                          {t.name}
                          {i === 0 ? ' (latest)' : ''}
                        </option>
                      ))}
                    </Select>
                  )}
                </div>
              }
            />
          )}
        </>
      )}
    </Modal>
  );
}

// ---------------------------------------------------------------- remove

export function RemoveRepoDialog({ repo, onClose, onRemoved, deleteFolder }: { repo: RepoSummary; onClose: () => void; onRemoved: (remoteMissing: boolean, folderDeleted: boolean) => void; deleteFolder?: boolean }) {
  const [options, setOptions] = useState<(AuthContext & { remoteUrl: string | null }) | null>(null);
  const auth = CONFIGURED;
  const [typed, setTyped] = useState('');
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<FriendlyError | null>(null);
  const [optionsError, setOptionsError] = useState<unknown>(null);
  const [optionsTry, setOptionsTry] = useState(0);
  const needsAuth = !!options?.remoteUrl && !/^(file:|[a-z]:[\\/]|\/|\.)/i.test(options.remoteUrl);

  useEffect(() => {
    setOptionsError(null);
    if (!repo.exists) {
      setOptions({ authOptions: [], remoteUrl: null } as unknown as AuthContext & { remoteUrl: string | null });
      return;
    }
    call('repo:authOptions', { repoId: repo.id, purpose: 'fetch' })
      .then(setOptions)
      .catch(setOptionsError);
  }, [repo.id, repo.exists, optionsTry]);

  const ready = typed === repo.name && (!needsAuth || !!auth.input) && !busy;

  const run = async () => {
    setBusy(true);
    setError(null);
    try {
      const r = await call('repo:remove', { repoId: repo.id, auth: needsAuth ? auth.input ?? undefined : undefined, deleteFolder });
      onRemoved(!!r?.remoteMissing, !!r?.folderDeleted);
    } catch (err) {
      setError(toFriendly(err));
      setBusy(false);
    }
  };

  return (
    <Modal
      title="Remove repository"
      icon={<Icon name="warn" />}
      size="sm"
      alert
      onClose={onClose}
      busy={busy}
      working={`Removing ${repo.name}`}
      footer={
        <>
          <button className="btn cancel" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <Button variant="danger" solid busy={busy} onClick={run} disabled={!ready}>
            {needsAuth ? 'Verify & remove' : 'Remove'}
          </Button>
        </>
      }
    >
      <div className="pu-chips mb">
        <span className="pu-chip"><Icon name="pin" size={14} /> Off the sidebar</span>
        <span className="pu-chip"><Icon name="key" size={14} /> Saved credentials forgotten</span>
        {deleteFolder ? <span className="pu-chip warn" title={repo.path}><Icon name="trash" size={14} /> Folder → Recycle Bin</span> : <span className="pu-chip ok" title={repo.path}><Icon name="folder" size={14} /> Files stay on disk</span>}
      </div>
      {error && <ErrorPanel error={error} onAction={() => void run()} available={['retry']} />}
      {!!optionsError && <LoadError what="how this repository signs in" error={optionsError} onRetry={() => setOptionsTry((n) => n + 1)} />}
      {!options && !optionsError && <Spinner label="Checking how it signs in…" />}
      <label className="field">
        <span>
          Type <strong>{repo.name}</strong> to confirm
        </span>
        <input autoFocus value={typed} onChange={(e) => setTyped(e.target.value)} />
      </label>
    </Modal>
  );
}
