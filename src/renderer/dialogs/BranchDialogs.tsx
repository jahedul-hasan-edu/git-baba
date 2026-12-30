import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import type {
  BranchDeletePreview,
  BranchDeleteResult,
  BranchPublishPreview,
  BranchSwitchPreview,
  ErrorAction,
  FriendlyError,
  NewBranchChanges,
  SwitchStrategy,
} from '../../shared/types';
import { Footer, useAuthState } from './branchDialogParts';
import { DoneToast } from '../components/DoneToast';
import { ErrorPanel } from '../components/ErrorPanel';
import { Modal } from '../components/ui/Modal';
import { call, toFriendly } from '../services/api';
import { useApp } from '../state/AppState';
import { PublishChanges } from './PublishChanges';
import { ChangesChoice, changesSummary } from './ChangesChoice';
import { Notice } from '../components/ui/Notice';
import { ActionRow } from '../components/ui/ActionRow';
import { Badge } from '../components/ui/Badge';
import { Button } from '../components/ui/Button';
import { Icon } from '../components/ui/Icon';
import { Loading } from '../components/ui/Loading';

export { MergeBranchesDialog } from './BranchMergeDialog';

// ---------------------------------------------------------------------------
// Switch branches (with uncommitted changes)
// ---------------------------------------------------------------------------

/** "RepoNav.tsx differs" or "RepoNav.tsx and 2 more differ": the files that are in the way. */
const inTheWay = (files: BranchSwitchPreview['files'], one: string, more: string) => {
  const name = files[0]?.path.split('/').filter(Boolean).pop() ?? 'A file';
  return files.length > 1 ? `${name} and ${files.length - 1} more ${more}` : `${name} ${one}`;
};

export function SwitchBranchDialog({ repoId, target, kind, onClose, onDone }: { repoId: string; target: string; kind: 'local' | 'remote'; onClose: () => void; onDone: () => void }) {
  const { toast, dismissToast, setRepoTab, selectRepo, showError } = useApp();
  /** Checking / switching with nothing to decide runs in a progress snackbar, not a window. */
  const progress = useRef<number | null>(null);
  const showProgress = (text: string) => {
    if (progress.current !== null) dismissToast(progress.current);
    progress.current = text ? toast(text, 'progress') : null;
  };
  /** What the progress snackbar says while work runs ('' once it ends): shown again if React remounts (development). */
  const progressText = useRef(`Checking your changes before switching to ${target}…`);
  const setProgress = (text: string) => {
    progressText.current = text;
    showProgress(text);
  };
  useEffect(() => {
    if (progressText.current) showProgress(progressText.current);
    return () => showProgress('');
  }, []); // eslint-disable-line react-hooks/exhaustive-deps
  /** Another worktree folder that already has this branch checked out (Git allows one folder per branch). */
  const [heldBy, setHeldBy] = useState<string | null>(null);
  const [preview, setPreview] = useState<BranchSwitchPreview | null>(null);
  const [error, setError] = useState<FriendlyError | null>(null);
  /** The action that runs. */
  const [running, setRunning] = useState<SwitchStrategy | null>(null);

  /** A refusal with nothing to decide (a merge in progress, …): one line in a snackbar, no window. */
  const snack = (err: unknown) => {
    setProgress('');
    const f = toFriendly(err);
    toast(`Can't switch to ${target} — ${f.message.replace(/\.$/, '')}`, 'warning');
    onClose();
  };

  const execute = useCallback(
    async (p: BranchSwitchPreview, s: SwitchStrategy) => {
      setRunning(s);
      setError(null);
      try {
        const r = await call('git:switchExecute', { repoId, confirmationId: p.confirmationId, strategy: s });
        setProgress('');
        toast(r.message, r.outcome === 'conflicts' ? 'warning' : r.outcome === 'stashed' ? 'info' : 'success');
        onDone();
        if (r.outcome === 'conflicts') setRepoTab('changes');
      } catch (err) {
        // A review counts for one try, so the next pick needs a new one.
        const again = p.files.length > 0 ? await call('git:switchPreview', { repoId, target, kind }).catch(() => null) : null;
        // Nothing to decide here (no uncommitted files): a refusal is just a snackbar.
        if (!again?.files.length) return snack(err);
        setPreview(again);
        setError(toFriendly(err));
        setRunning(null);
      }
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [repoId, target, kind, toast, onDone, setRepoTab],
  );

  // Checks once (React runs mount effects twice in development).
  const started = useRef(false);
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    const local = kind === 'local' ? target : null;
    (local ? call('git:worktrees', { repoId }).catch(() => []) : Promise.resolve([]))
      .then((list) => {
        const holder = list.find((w) => w.branch === local && !w.current && !w.prunable);
        if (holder) {
          setProgress('');
          setHeldBy(holder.path);
          return null;
        }
        return call('git:switchPreview', { repoId, target, kind });
      })
      .then((p) => {
        if (!p) return;
        setPreview(p);
        // Nothing uncommitted: there is nothing to decide, switch right away.
        if (p.files.length === 0) {
          setProgress(`Switching to ${p.target}…`);
          void execute(p, 'carry');
        } else setProgress('');
      })
      .catch(snack);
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

  // Checking, or switching with nothing to decide: only the progress snackbar shows.
  if (!preview || preview.files.length === 0) return null;

  const { files, current, createsLocalFrom } = preview;
  const to = preview.target;
  const conflicts = files.filter((f) => f.state === 'conflict').length;
  const count = files.length === 1 ? 'file' : `${files.length} files`;
  const choices: { id: SwitchStrategy; icon: ReactNode; title: string; note: string; badge?: ReactNode; blocked?: boolean }[] = [
    {
      id: 'carry',
      icon: <Icon name="forward" />,
      title: 'Bring changes as-is',
      note: preview.canCarry ? 'Your files stay as they are' : `Blocked: ${inTheWay(files.filter((f) => f.state !== 'safe'), 'differs', 'differ')} on ${to}`,
      blocked: !preview.canCarry,
    },
    {
      id: 'stash-apply',
      icon: <Icon name="archive" />,
      title: 'Stash, switch & re-apply',
      note: !preview.canReapply
        ? `Blocked: ${inTheWay(files.filter((f) => f.state === 'blocked'), 'is', 'are')} already on ${to}`
        : conflicts > 0
          ? `Resolve ${conflicts === 1 ? 'it' : 'them'} on ${to}. A backup stash is kept.`
          : `Your changes follow you to ${to}${files.some((f) => f.staged) ? ', unstaged' : ''}`,
      badge: preview.canReapply && conflicts > 0 && <Badge tone="warn">{preview.predictionAvailable ? `${conflicts} conflict${conflicts === 1 ? '' : 's'}` : `${conflicts} may conflict`}</Badge>,
      blocked: !preview.canReapply,
    },
    { id: 'stash', icon: <Icon name="box" />, title: 'Stash & switch clean', note: 'Changes wait in a stash' },
  ];

  return (
    <Modal
      title="Switch branch"
      sub={
        <>
          <span className="branch-pill ellipsis" title={current ?? undefined}>
            {current ?? 'detached HEAD'}
          </span>
          <Icon name="forward" size={14} />
          <span className="branch-pill ellipsis" title={to}>
            {to}
          </span>
          {createsLocalFrom && <Badge title={`Creates the local branch ${to} from ${createsLocalFrom}`}>New</Badge>}
        </>
      }
      size="sm"
      onClose={onClose}
      busy={!!running}
      working={`Switching to ${to}`}
      footer={
        <>
          <span className="grow small muted">Pick an action to switch</span>
          <Button onClick={onClose} disabled={!!running}>
            Cancel
          </Button>
        </>
      }
    >
      <div className="ui-stack">
        {error && <ErrorPanel error={error} />}
        <div className="row">
          <i className="ui-dot ui-dot-warn" aria-hidden />
          <span>
            <strong>
              {files.length} uncommitted file{files.length === 1 ? '' : 's'}
            </strong>{' '}
            <span className="muted">· nothing is lost</span>
          </span>
        </div>
        <div className="ui-actions">
          {choices.map(({ id, blocked, badge, ...row }) => (
            <ActionRow
              key={id}
              {...row}
              size="lg"
              variant={preview.recommended === id ? 'main' : 'neutral'}
              badge={badge || (preview.recommended === id && <Badge tone="ok">Recommended</Badge>)}
              disabled={blocked || !!running}
              aria-busy={running === id || undefined}
              onClick={() => void execute(preview, id)}
            />
          ))}
          <ActionRow
            size="lg"
            icon={<Icon name="commit" />}
            title="Commit first"
            note={`Stay here and commit the ${count}`}
            disabled={!!running}
            onClick={() => {
              onClose();
              setRepoTab('changes');
            }}
          />
        </div>
      </div>
    </Modal>
  );
}

// ---------------------------------------------------------------------------
// Create & publish a branch
// ---------------------------------------------------------------------------

export function PublishBranchDialog({ repoId, name, base, changes, onClose, onDone }: { repoId: string; name: string; base: string; changes?: NewBranchChanges; onClose: () => void; onDone: () => void }) {
  const { toast } = useApp();
  // Publishes with the configured sign-in, without showing anything once the changes are decided.
  const configured = true;
  const fallback = false;
  const silentStarted = useRef(false);
  const [preview, setPreview] = useState<BranchPublishPreview | null>(null);
  const [error, setError] = useState<FriendlyError | null>(null);
  const [busy, setBusy] = useState(false);
  const [switchTo, setSwitchTo] = useState(true);
  const [commitPending, setCommitPending] = useState(false);
  const [commitMessage, setCommitMessage] = useState('');
  /** What happens to uncommitted changes: asked first, before anything is published. */
  const [mode, setMode] = useState<NewBranchChanges>(changes ?? 'carry');
  const [stage, setStage] = useState<'changes' | 'publish'>(changes ? 'publish' : 'changes');
  const { auth, resetAuth } = useAuthState();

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

  // No uncommitted changes to decide on: publish straight away, no confirmation screen.
  useEffect(() => {
    if (preview && !asks && stage === 'changes') setStage('publish');
  }, [preview, asks, stage]);

  const silent = configured && !fallback && (stage === 'publish' || (!!preview && !asks));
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
      // Done: a toast, no result window.
      toast(`Published ${r.branch} to ${r.remote}/${r.branch}`, 'success');
      return onDone();
    } catch (err) {
      const friendly = toFriendly(err);
      if (silentRun) {
        toast(`Publish didn't go through — ${friendly.title.replace(/\.$/, '')}. Check Security & access.`, 'warning');
        return onClose();
      }
      setError(friendly);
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
        busy={busy}
        working={`Creating ${name}`}
        size="lg"
        footer={
          <>
            <span className="spacer grow" />
            <button className="btn cancel" onClick={onClose} disabled={busy}>
              Cancel
            </button>
            <Button busy={busy} onClick={() => void createOnly()} title="Create it on this computer only; publish later">
              Create only
            </Button>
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

  if (silent || (!preview && !error)) return null;

  const commitInvalid = willCommit && !commitMessage.trim();
  return (
    <Modal
      title={`Create & publish ${name}`}
      onClose={onClose}
      busy={busy}
      working={`Publishing ${name}`}
      size="lg"
      footer={<Footer auth={auth} busy={busy} disabled={!preview || commitInvalid} label="Create & publish" onCancel={onClose} onRun={() => void run()} />}
    >
      {error && <ErrorPanel error={error} onAction={(a: ErrorAction) => (a === 'review-auth' ? resetAuth() : a === 'retry' ? void run() : undefined)} available={['review-auth', 'retry']} onSwitched={() => { resetAuth(); void load(); }} />}
      {!preview && !error && <Loading size="sm" />}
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
                <span className="pb-remote"><Icon name="cloud" size={14} /> {preview.remote?.name}/{name}</span>
                <span className="small muted ellipsis">{preview.account?.login ? `as ${preview.account.login}` : 'no account associated'}</span>
              </div>
            </div>

            {preview.remoteTrackingExists && (
              <Notice tone="warn">
                {preview.remote?.name}/{name} already exists (as of your last fetch). Publishing only succeeds if it is a fast-forward — nothing is overwritten.
              </Notice>
            )}

            {asks && (
              <div className="chc-sum">
                <span className="chc-ic" aria-hidden>
                  {mode === 'carry' ? <Icon name="forward" size={14} /> : mode === 'stash' ? <Icon name="box" size={14} /> : <Icon name="pause" size={14} />}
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
  const { auth, resetAuth } = useAuthState();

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

  if (result) return <DoneToast text={result.messages.join(' · ')} onDone={onDone} />;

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
      title="Delete branch"
      icon={<Icon name="warn" />}
      onClose={onClose}
      busy={busy}
      working={`Deleting ${branch}`}
      size="sm"
      alert
      footer={<Footer auth={auth} busy={busy} disabled={!preview || blocked} label="Authenticate & delete" onCancel={onClose} onRun={run} danger />}
    >
      {error && <ErrorPanel error={error} onAction={(a: ErrorAction) => (a === 'review-auth' ? resetAuth() : a === 'retry' ? void run() : undefined)} available={['review-auth', 'retry']} onSwitched={() => { resetAuth(); void load(); }} />}
      {!preview && !error && <Loading size="sm" label="Checking the branch" />}
      {preview && (
        <>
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
            <Notice tone="danger">
              {lostCommits} commit(s) exist only on what you are deleting and will no longer be on any branch.
            </Notice>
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
        </>
      )}
    </Modal>
  );
}
