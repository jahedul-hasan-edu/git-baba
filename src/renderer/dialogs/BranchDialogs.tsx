import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import type {
  BranchDeletePreview,
  BranchDeleteResult,
  BranchPublishPreview,
  BranchPublishResult,
  BranchSwitchPreview,
  ErrorAction,
  FriendlyError,
  NewBranchChanges,
  SwitchFileState,
  SwitchStrategy,
} from '../../shared/types';
import { BranchAuth, Footer, Result, useAuthState } from './branchDialogParts';
import { ErrorPanel } from '../components/ErrorPanel';
import { Modal, Spinner } from '../components/Modal';
import { call, toFriendly } from '../services/api';
import { useApp } from '../state/AppState';
import { PublishChanges } from './PublishChanges';
import { ChangesChoice, changesSummary } from './ChangesChoice';

export { MergeBranchesDialog } from './BranchMergeDialog';

// ---------------------------------------------------------------------------
// Switch branches (with uncommitted changes)
// ---------------------------------------------------------------------------

const STATE_INFO: Record<SwitchFileState, { label: string; cls: string; help: string }> = {
  safe: { label: 'comes along', cls: 'ok', help: 'Unchanged on the target branch — your edit simply comes along.' },
  merges: { label: 'merges cleanly', cls: 'info', help: 'Changed on the target branch too, but your edits merge without overlapping.' },
  conflict: { label: 'conflict', cls: 'danger', help: 'Your edits and the target branch overlap — you decide line by line.' },
  blocked: { label: 'exists on target', cls: 'warn', help: 'This untracked file of yours also exists on the target branch.' },
};

const svg = (d: ReactNode, size = 16) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.8" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
    {d}
  </svg>
);
const SWB_ICONS = {
  carry: svg(<path d="M5 12h14M13 6l6 6-6 6" />),
  reapply: svg(<><rect x="3" y="4" width="18" height="5" rx="1.5" /><path d="M5 9v9a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V9M10 13h4" /></>),
  stash: svg(<><path d="M12 3l8 4.5v9L12 21l-8-4.5v-9z" /><path d="M4 7.5l8 4.5 8-4.5M12 12v9" /></>),
  commit: svg(<><circle cx="12" cy="12" r="3.5" /><path d="M3 12h5.5M15.5 12H21" /></>),
  lock: svg(<><rect x="5" y="11" width="14" height="9" rx="2" /><path d="M8 11V8a4 4 0 0 1 8 0v3" /></>, 15),
  chevron: svg(<path d="M9 6l6 6-6 6" />, 15),
};

export function SwitchBranchDialog({ repoId, target, kind, onClose, onDone }: { repoId: string; target: string; kind: 'local' | 'remote'; onClose: () => void; onDone: () => void }) {
  const { toast, setRepoTab, selectRepo, showError } = useApp();
  /** Another worktree folder that already has this branch checked out (Git allows one folder per branch). */
  const [heldBy, setHeldBy] = useState<string | null>(null);
  const [preview, setPreview] = useState<BranchSwitchPreview | null>(null);
  const [error, setError] = useState<FriendlyError | null>(null);
  const [strategy, setStrategy] = useState<SwitchStrategy>('carry');
  const [busy, setBusy] = useState(false);
  const [filter, setFilter] = useState<SwitchFileState | 'all'>('all');

  const execute = useCallback(
    async (p: BranchSwitchPreview, s: SwitchStrategy) => {
      setBusy(true);
      setError(null);
      try {
        const r = await call('git:switchExecute', { repoId, confirmationId: p.confirmationId, strategy: s });
        toast(r.message, r.outcome === 'conflicts' ? 'warning' : r.outcome === 'stashed' ? 'info' : 'success');
        onDone();
        if (r.outcome === 'conflicts') setRepoTab('conflicts');
      } catch (err) {
        setError(toFriendly(err));
        setBusy(false);
      }
    },
    [repoId, toast, onDone, setRepoTab],
  );

  useEffect(() => {
    const local = kind === 'local' ? target : null;
    (local ? call('git:worktrees', { repoId }).catch(() => []) : Promise.resolve([]))
      .then((list) => {
        const holder = list.find((w) => w.branch === local && !w.current && !w.prunable);
        if (holder) {
          setHeldBy(holder.path);
          return null;
        }
        return call('git:switchPreview', { repoId, target, kind });
      })
      .then((p) => {
        if (!p) return;
        setPreview(p);
        setStrategy(p.recommended);
        // Nothing uncommitted: there is nothing to decide, switch right away.
        if (p.files.length === 0) void execute(p, 'carry');
      })
      .catch((err) => setError(toFriendly(err)));
  }, [repoId, target, kind, execute]);

  if (heldBy) {
    const openIt = () =>
      call('git:worktreeOpen', { repoId, path: heldBy })
        .then((r) => {
          selectRepo(r.id);
          onClose();
        })
        .catch(showError);
    return (
      <Modal
        title={`${target} is open in another worktree`}
        onClose={onClose}
        footer={
          <>
            <button className="btn cancel" onClick={onClose}>
              Cancel
            </button>
            <button className="btn primary" onClick={() => void openIt()}>
              Open that worktree
            </button>
          </>
        }
      >
        <p>
          <strong>{target}</strong> is already checked out in <code>{heldBy}</code>. Git lets a branch be checked out in only one folder at a time, so this folder can't switch to it.
        </p>
        <p className="small muted">
          To work on {target}, open that worktree. To bring {target}'s commits into the branch here instead, merge it — no switch is needed. Nothing was changed.
        </p>
      </Modal>
    );
  }

  if (preview && preview.files.length === 0 && !error) return <Modal title={`Switching to ${preview.target}`} onClose={onClose} locked><Spinner label="Switching…" /></Modal>;

  const files = preview?.files ?? [];
  const n = files.length;
  /** First file that keeps a plain switch from working: named in the blocked row. */
  const blocker = files.find((f) => f.state !== 'safe');
  const base = (p: string) => p.split(/[\\/]/).pop() ?? p;
  const conflicts = files.filter((f) => f.state === 'conflict').length;
  const rows: { id: SwitchStrategy | 'commit'; icon: ReactNode; title: string; hint: string; blocked: string | null }[] = preview
    ? [
        { id: 'carry', icon: SWB_ICONS.carry, title: 'Bring changes as-is', hint: `Plain switch to ${preview.target}`, blocked: preview.canCarry ? null : `Blocked: ${blocker ? base(blocker.path) : 'a file'} differs on ${preview.target}` },
        {
          id: 'stash-apply',
          icon: SWB_ICONS.reapply,
          title: 'Stash, switch & re-apply',
          hint: conflicts ? `${conflicts} conflict${conflicts === 1 ? '' : 's'} to resolve on ${preview.target}` : `Your changes follow you to ${preview.target}`,
          blocked: preview.canReapply ? null : `Blocked: ${files.filter((f) => f.state === 'blocked').length} untracked file(s) exist on ${preview.target}`,
        },
        { id: 'stash', icon: SWB_ICONS.stash, title: 'Stash & switch clean', hint: 'Changes wait in a stash', blocked: null },
        { id: 'commit', icon: SWB_ICONS.commit, title: 'Commit first', hint: `Stay here and commit the ${n} file${n === 1 ? '' : 's'}`, blocked: null },
      ]
    : [];
  const pick = (id: SwitchStrategy | 'commit') => {
    if (!preview || busy) return;
    if (id === 'commit') {
      onClose();
      setRepoTab('changes');
      return;
    }
    setStrategy(id);
    void execute(preview, id);
  };

  return (
    <Modal
      title={
        <span className="swb-head">
          Switch branch
          <span className="swb-route">
            {preview && (
              <>
                <code className="swb-ref">{preview.current ?? 'HEAD'}</code>
                <span className="swb-arrow">→</span>
              </>
            )}
            <code className="swb-ref to">{preview?.target ?? target}</code>
          </span>
        </span>
      }
      size="narrow"
      onClose={onClose}
      locked={busy}
      footer={
        <>
          <span className="small muted">{busy ? 'Switching…' : preview && !error ? 'Pick an action to switch' : ''}</span>
          <span className="spacer" />
          <button className="btn cancel" onClick={onClose} disabled={busy}>
            Cancel
          </button>
        </>
      }
    >
      <div className="swb">
        {error && <ErrorPanel error={error} />}
        {!preview && !error && <Spinner label="Checking your changes…" />}
        {preview && (
          <>
            <div className="swb-status">
              <span className="swb-dot" />
              <strong>
                {n} uncommitted file{n === 1 ? '' : 's'}
              </strong>
              <span className="muted">· nothing is lost</span>
              <button className="swb-show" onClick={() => setFilter(filter === 'all' ? 'safe' : 'all')}>
                {filter === 'all' ? 'Show' : 'Hide'}
              </button>
            </div>
            {filter !== 'all' && (
              <div className="swb-files">
                {files.map((f) => (
                  <div key={f.path} className="swb-file" title={STATE_INFO[f.state].help}>
                    <span className="mono ellipsis grow">{f.path}</span>
                    <span className={`badge ${STATE_INFO[f.state].cls}`}>{STATE_INFO[f.state].label}</span>
                  </div>
                ))}
              </div>
            )}
            <div className="swb-opts">
              {rows.map((o) => {
                const rec = preview.recommended === o.id && !o.blocked;
                const running = busy && strategy === o.id;
                return (
                  <button key={o.id} className={`swb-opt ${rec ? 'rec' : ''}`} disabled={!!o.blocked || busy} onClick={() => pick(o.id)} title={o.blocked ?? o.hint}>
                    <span className="swb-ic">{o.icon}</span>
                    <span className="swb-txt">
                      <span className="swb-t">
                        {o.title} {rec && <span className="swb-rec">Recommended</span>}
                      </span>
                      <span className="swb-h">{o.blocked ?? o.hint}</span>
                    </span>
                    <span className="swb-go">{o.blocked ? SWB_ICONS.lock : running ? <span className="spinner" /> : SWB_ICONS.chevron}</span>
                  </button>
                );
              })}
            </div>
          </>
        )}
      </div>
    </Modal>
  );
}

// ---------------------------------------------------------------------------
// Create & publish a branch
// ---------------------------------------------------------------------------

export function PublishBranchDialog({ repoId, name, base, changes, onClose, onDone }: { repoId: string; name: string; base: string; changes?: NewBranchChanges; onClose: () => void; onDone: () => void }) {
  const { toast, repos } = useApp();
  // "Sign in as" saved: publish without showing anything; the dialog is the fallback to choose another way.
  const configured = !!repos.find((r) => r.id === repoId)?.settings.signIn;
  const [fallback, setFallback] = useState(false);
  const silentStarted = useRef(false);
  const [preview, setPreview] = useState<BranchPublishPreview | null>(null);
  const [error, setError] = useState<FriendlyError | null>(null);
  const [busy, setBusy] = useState(false);
  const [switchTo, setSwitchTo] = useState(true);
  const [commitPending, setCommitPending] = useState(false);
  const [commitMessage, setCommitMessage] = useState('');
  const [result, setResult] = useState<BranchPublishResult | null>(null);
  /** What happens to uncommitted changes: asked first, before anything is published. */
  const [mode, setMode] = useState<NewBranchChanges>(changes ?? 'carry');
  const [stage, setStage] = useState<'changes' | 'publish'>(changes ? 'publish' : 'changes');
  const { auth, authKey, onAuth, resetAuth } = useAuthState();

  const load = useCallback(async () => {
    setError(null);
    try {
      setPreview(await call('git:publishPreview', { repoId, name, base: base || undefined }));
    } catch (err) {
      setPreview(null);
      setError(toFriendly(err));
    }
  }, [repoId, name, base]);
  useEffect(() => {
    void load();
  }, [load]);
  useEffect(() => {
    if (!configured || fallback || stage !== 'publish' || !preview || silentStarted.current) return;
    silentStarted.current = true;
    toast(`Publishing ${name}…`, 'info');
    void run(true);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [configured, fallback, stage, preview]);

  /** A brand-new branch with work in progress: the changes need a decision. */
  const asks = !!preview && preview.pendingFiles.length > 0 && !preview.localExists;
  const willCommit = commitPending && (!asks || mode === 'carry');
  const from = preview?.currentBranch ?? 'HEAD';

  const silent = configured && !fallback && stage === 'publish';
  const run = async (silentRun = false) => {
    const input = silentRun ? ({ method: 'configured' } as const) : auth.input;
    if (!preview || !input) return;
    setBusy(true);
    setError(null);
    try {
      const r = await call('git:publishExecute', {
          repoId,
          confirmationId: preview.confirmationId,
          auth: input,
          switchTo: asks ? mode !== 'leave' : switchTo || willCommit,
          commitMessage: willCommit ? commitMessage.trim() : undefined,
          changes: asks ? mode : undefined,
        });
      if (silentRun) {
        toast(`Published ${r.branch} to ${r.remote}/${r.branch}`, 'success');
        return onDone();
      }
      setResult(r);
    } catch (err) {
      setError(toFriendly(err));
      if (silentRun) setFallback(true);
      else if (input.method !== 'ssh') resetAuth();
      await load();
    } finally {
      setBusy(false);
    }
  };

  /** Create the branch now (nothing pushed); publishing can follow any time later. */
  const createOnly = async () => {
    setBusy(true);
    setError(null);
    try {
      const r = await call('git:createBranch', { repoId, name, startPoint: base || undefined, switchTo: mode !== 'leave', changes: mode });
      toast(
        mode === 'leave'
          ? `Created ${name}. You are still on ${from} with your changes.`
          : r.stashed
            ? `Created ${name} and switched to it. Your changes are stashed on ${from}.`
            : `Created ${name} and switched to it. Your changes came along.`,
        'success',
      );
      onDone();
    } catch (err) {
      setError(toFriendly(err));
      setBusy(false);
    }
  };

  if (asks && stage === 'changes' && preview) {
    return (
      <Modal
        title={`New branch ${name}`}
        onClose={onClose}
        locked={busy}
        size="wide"
        footer={
          <>
            <span className="spacer grow" />
            <button className="btn cancel" onClick={onClose} disabled={busy}>
              Cancel
            </button>
            <button className="btn" onClick={() => void createOnly()} disabled={busy} title="Create it on this computer only; publish later">
              {busy ? 'Creating…' : 'Create only'}
            </button>
            <button className="btn primary" onClick={() => setStage('publish')} disabled={busy}>
              Next: Publish →
            </button>
          </>
        }
      >
        {error && <ErrorPanel error={error} />}
        <div className="grid-2" style={{ gap: 20, alignItems: 'start' }}>
          <div className="pb">
            <div className="chc-route">
              <span className="branch-pill">{from}</span>
              <span className="muted">→</span>
              <span className="branch-pill pb-new">{name}</span>
              <span className="mono small muted" title={preview.baseSubject}>
                {preview.baseOid.slice(0, 7)}
              </span>
            </div>
            <PublishChanges
              repoId={repoId}
              branch={name}
              canCommit={false}
              include={false}
              onInclude={() => undefined}
              message=""
              onMessage={() => undefined}
              onUndone={() => void load()}
              disabled={busy}
              listOnly
              stayText=""
            />
          </div>
          <div>
            <h3 className="chc-h">Where should your changes go?</h3>
            <ChangesChoice value={mode} onChange={setMode} count={preview.pendingFiles.length} from={from} to={name} disabled={busy} />
          </div>
        </div>
      </Modal>
    );
  }

  if (silent) return null;

  if (result) {
    return (
      <Result title="Branch Published" ok onDone={onDone}>
        <div className="banner ok">
          <span className="icon">✓</span>
          <div>
            <strong>
              {result.branch} was created and published to {result.remote}/{result.branch}.
            </strong>
            <div className="small">
              Remote verified at <span className="mono">{result.verifiedRemoteOid.slice(0, 12)}</span> (same as the local branch). Upstream tracking is set.
            </div>
            {result.stashed && <div className="small">Your uncommitted changes are saved in the stash “{result.stashed}”.</div>}
            {!result.switched && <div className="small">You are still on your previous branch, and your changes stayed there.</div>}
            {result.committed && (
              <div className="small">
                Committed your pending changes as <span className="mono">{result.committed.shortHash}</span> “{result.committed.subject}”.
              </div>
            )}
            <div className="small">Authentication: {result.authDescription}</div>
          </div>
        </div>
      </Result>
    );
  }

  const commitInvalid = willCommit && !commitMessage.trim();
  return (
    <Modal
      title={`Create & Publish ${name}`}
      onClose={onClose}
      locked={busy}
      size="wide"
      footer={<Footer auth={auth} busy={busy} disabled={!preview || commitInvalid} label="Create & Publish" busyLabel="Publishing…" onCancel={onClose} onRun={() => void run()} />}
    >
      {error && <ErrorPanel error={error} onAction={(a: ErrorAction) => (a === 'review-auth' ? resetAuth() : a === 'retry' ? void run() : undefined)} available={['review-auth', 'retry']} onSwitched={() => { resetAuth(); void load(); }} />}
      {!preview && !error && <Spinner label="Preparing…" />}
      {preview && (
        <div className="grid-2" style={{ gap: 20, alignItems: 'start' }}>
          <div className="pb">
            <div className="pb-route">
              <div className="pb-end">
                <span className="pb-k">From</span>
                <span className="branch-pill">{preview.base}</span>
                <span className="small muted ellipsis" title={preview.baseSubject}>
                  <span className="mono">{preview.baseOid.slice(0, 7)}</span> {preview.baseSubject}
                </span>
              </div>
              <span className="pb-arrow" aria-hidden>
                <i />
              </span>
              <div className="pb-end mid">
                <span className="pb-k">New branch</span>
                <span className="branch-pill pb-new">{name}</span>
                {preview.localExists && <span className="small muted">exists locally — reused</span>}
              </div>
              <span className="pb-arrow" aria-hidden>
                <i />
              </span>
              <div className="pb-end right">
                <span className="pb-k">Publish to</span>
                <span className="pb-remote">☁ {preview.remote?.name}/{name}</span>
                <span className="small muted ellipsis">{preview.account?.login ? `as ${preview.account.login}` : 'no account associated'}</span>
              </div>
            </div>

            {preview.remoteTrackingExists && (
              <div className="banner warn small">
                <span className="icon">⚠</span>
                <div>
                  {preview.remote?.name}/{name} already exists (as of your last fetch). Publishing only succeeds if it is a fast-forward — nothing is overwritten.
                </div>
              </div>
            )}

            {asks && (
              <div className="chc-sum">
                <span className="chc-ic" aria-hidden>
                  {mode === 'carry' ? '➜' : mode === 'stash' ? '⧈' : '⏸'}
                </span>
                <span className="grow small">{changesSummary(mode, preview.pendingFiles.length, from, name)}</span>
                <button className="link small" disabled={busy} onClick={() => setStage('changes')}>
                  Change
                </button>
              </div>
            )}

            {preview.pendingFiles.length > 0 && (!asks || mode === 'carry') && (
              <PublishChanges
                repoId={repoId}
                branch={name}
                canCommit={preview.canCommitPending}
                include={commitPending}
                onInclude={setCommitPending}
                message={commitMessage}
                onMessage={setCommitMessage}
                onUndone={() => void load()}
                disabled={busy}
                {...(asks ? { stayLabel: 'Uncommitted', stayText: '' } : {})}
              />
            )}

            <ol className="pb-steps">
              {asks && mode === 'stash' && (
                <li>
                  <b>Stash</b> {preview.pendingFiles.length} change{preview.pendingFiles.length === 1 ? '' : 's'} on {from}
                </li>
              )}
              <li>
                <b>{preview.localExists ? 'Reuse' : 'Create'}</b> {name} at <span className="mono">{preview.baseOid.slice(0, 7)}</span>
                {asks ? (mode === 'leave' ? `, you stay on ${from}` : ' and switch to it') : ' and check it contains the base'}
              </li>
              {willCommit && (
                <li>
                  <b>Commit</b> {preview.pendingFiles.length} change{preview.pendingFiles.length === 1 ? '' : 's'} on {name}
                </li>
              )}
              <li>
                <b>Push</b> to {preview.remote?.name}/{name} and set upstream tracking
              </li>
              <li>
                <b>Verify</b> the remote points at the same commit — success is only reported then
              </li>
            </ol>
            {!asks && (
            <label className="check small">
              <input type="checkbox" checked={switchTo || commitPending} disabled={commitPending} onChange={(e) => setSwitchTo(e.target.checked)} /> Switch to {name} afterwards
              {commitPending && <span className="muted"> (needed to commit there)</span>}
            </label>
            )}
          </div>
          <BranchAuth repoId={repoId} ctx={preview} remoteUrl={preview.remote?.url ?? null} authKey={authKey} onChange={onAuth} forceChoose={fallback} />
        </div>
      )}
    </Modal>
  );
}

// ---------------------------------------------------------------------------
// Delete a branch (local and/or remote)
// ---------------------------------------------------------------------------

export function DeleteBranchDialog({ repoId, branch, kind, onClose, onDone }: { repoId: string; branch: string; kind: 'local' | 'remote'; onClose: () => void; onDone: () => void }) {
  const [preview, setPreview] = useState<BranchDeletePreview | null>(null);
  const [error, setError] = useState<FriendlyError | null>(null);
  const [busy, setBusy] = useState(false);
  const [deleteLocal, setDeleteLocal] = useState(kind === 'local');
  const [deleteRemote, setDeleteRemote] = useState(kind === 'remote');
  const [force, setForce] = useState(false);
  const [typed, setTyped] = useState('');
  const [sure, setSure] = useState(false);
  const [result, setResult] = useState<BranchDeleteResult | null>(null);
  const { auth, authKey, onAuth, resetAuth } = useAuthState();

  const load = useCallback(async () => {
    setError(null);
    try {
      setPreview(await call('git:deletePreview', { repoId, branch, kind }));
    } catch (err) {
      setPreview(null);
      setError(toFriendly(err));
    }
  }, [repoId, branch, kind]);
  useEffect(() => {
    void load();
  }, [load]);

  const run = async () => {
    if (!preview || !auth.input) return;
    setBusy(true);
    setError(null);
    try {
      setResult(await call('git:deleteExecute', { repoId, confirmationId: preview.confirmationId, auth: auth.input, deleteLocal, deleteRemote, force, confirmed: true }));
    } catch (err) {
      const f = toFriendly(err);
      if (f.code === 'branch-not-merged') setForce(true);
      setError(f);
      if (auth.input.method !== 'ssh') resetAuth();
      await load();
    } finally {
      setBusy(false);
    }
  };

  if (result) {
    return (
      <Result title="Branch Deleted" ok onDone={onDone}>
        <div className="banner ok">
          <span className="icon">✓</span>
          <div>
            {result.messages.map((m) => (
              <div key={m}>{m}</div>
            ))}
            {result.authDescription && <div className="small">Authentication: {result.authDescription}</div>}
          </div>
        </div>
      </Result>
    );
  }

  const local = preview?.local;
  const remote = preview?.remote;
  const lostCommits = remote && deleteRemote ? (deleteLocal ? remote.uniqueCommitsWithLocal : remote.uniqueCommits) : 0;
  const localUnmerged = !!local && deleteLocal && !local.merged;
  const needsTyping = (localUnmerged && force) || lostCommits > 0;
  const confirmName = local?.name ?? remote?.branch ?? branch;
  const nothing = !deleteLocal && !deleteRemote;
  const blocked = nothing || (deleteLocal && !!local?.current) || (deleteRemote && !!remote?.isDefault) || (localUnmerged && !force) || !sure || (needsTyping && typed !== confirmName);

  return (
    <Modal
      title="Delete Branch"
      icon="⚠"
      onClose={onClose}
      locked={busy}
      size="wide"
      footer={<Footer auth={auth} busy={busy} disabled={!preview || blocked} label="Authenticate & Delete" busyLabel="Deleting…" onCancel={onClose} onRun={run} danger />}
    >
      {error && <ErrorPanel error={error} onAction={(a: ErrorAction) => (a === 'review-auth' ? resetAuth() : a === 'retry' ? void run() : undefined)} available={['review-auth', 'retry']} onSwitched={() => { resetAuth(); void load(); }} />}
      {!preview && !error && <Spinner label="Checking the branch…" />}
      {preview && (
        <div className="grid-2" style={{ gap: 20, alignItems: 'start' }}>
          <div>
            <h3>Branch to delete</h3>
            {local && (
              <label className={`radio-card ${deleteLocal ? 'selected' : ''}`}>
                <input type="checkbox" checked={deleteLocal} disabled={local.current} onChange={(e) => setDeleteLocal(e.target.checked)} />
                <div>
                  <strong>Local branch</strong> <span className="branch-pill">{local.name}</span> <span className="mono small muted">{local.oid.slice(0, 10)}</span>
                  {local.current && <div className="small text-danger">This branch is checked out. Switch to another branch first.</div>}
                  {!local.current && !local.merged && <div className="small text-warn">Has commits that are not merged into the current branch or its upstream.</div>}
                  {local.upstream && <div className="small muted">tracks {local.upstream}</div>}
                </div>
              </label>
            )}
            {remote && (
              <label className={`radio-card ${deleteRemote ? 'selected' : ''}`}>
                <input type="checkbox" checked={deleteRemote} disabled={remote.isDefault} onChange={(e) => setDeleteRemote(e.target.checked)} />
                <div>
                  <strong>Remote branch</strong>{' '}
                  <span className="branch-pill">
                    {remote.name}/{remote.branch}
                  </span>{' '}
                  <span className="small muted">{remote.url}</span>
                  {remote.isDefault && <div className="small text-danger">This is the repository's default branch and cannot be deleted here.</div>}
                  {!remote.oid && <div className="small muted">Not in your last fetch — it may already be gone on the remote.</div>}
                  <div className="small muted">Deleted on the server with the authentication you choose. Protected branches are refused by the server.</div>
                </div>
              </label>
            )}
            {!remote && kind === 'local' && <div className="small muted mb">This branch has no remote counterpart (as of your last fetch). Only the local branch can be deleted.</div>}
            {localUnmerged && (
              <label className="check text-warn">
                <input type="checkbox" checked={force} onChange={(e) => setForce(e.target.checked)} /> Force delete — I accept that its unmerged commits may be lost
              </label>
            )}
            {lostCommits > 0 && (
              <div className="banner danger small">
                <span className="icon">⚠</span>
                <div>{lostCommits} commit(s) exist only on what you are deleting and will no longer be on any branch.</div>
              </div>
            )}
            {needsTyping && (
              <div className="field">
                <label>
                  Type <span className="mono">{confirmName}</span> to confirm
                </label>
                <input value={typed} onChange={(e) => setTyped(e.target.value)} spellCheck={false} />
              </div>
            )}
            <label className="check">
              <input type="checkbox" checked={sure} onChange={(e) => setSure(e.target.checked)} /> Delete{' '}
              {[deleteLocal && local ? `local ${local.name}` : null, deleteRemote && remote ? `${remote.name}/${remote.branch}` : null].filter(Boolean).join(' and ') || 'nothing selected'}
            </label>
            <p className="small muted">Files in your working folder are not changed. The remote branch is deleted first; if the server refuses, nothing local is touched.</p>
          </div>
          <BranchAuth repoId={repoId} ctx={preview} remoteUrl={remote?.url ?? null} authKey={authKey} onChange={onAuth} />
        </div>
      )}
    </Modal>
  );
}
