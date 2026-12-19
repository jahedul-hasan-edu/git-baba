import { useCallback, useEffect, useState } from 'react';
import { providerInfo, providerLinks } from '../../shared/providers';
import type { BranchMergePreview, BranchMergeResult, ErrorAction, FriendlyError, MergeConflictStrategy, MergeIssue, MergeIssueCategory } from '../../shared/types';
import { ErrorPanel } from '../components/ErrorPanel';
import { Modal, Spinner, Working } from '../components/Modal';
import { ResultCard } from '../components/ResultCard';
import { call, toFriendly } from '../services/api';
import { useApp } from '../state/AppState';
import type { MergeMethod } from '../../shared/github';
import { METHOD_TEXT } from '../pages/github/MergeDialog';
import { Footer, Result, useAuthState } from './branchDialogParts';
import { Snack } from '../components/Snack';
import { DoneToast } from '../components/DoneToast';

/** What each method does to the target, in local terms. */
const LOCAL_METHOD: Record<MergeMethod, string> = {
  merge: 'Keeps every commit, joined by a merge commit.',
  squash: 'All changes become one new commit.',
  rebase: 'Replays each commit on top — straight history.',
};

/** Plain-language categories, so the user always knows what kind of problem it is. */
const CATEGORY: Record<MergeIssueCategory, { label: string; cls: string }> = {
  history: { label: 'Branch history', cls: 'warn' },
  'git-conflict': { label: 'Git conflict', cls: 'danger' },
  'working-tree': { label: 'Your working folder', cls: 'warn' },
  remote: { label: 'Remote state', cls: 'info' },
  'github-restriction': { label: 'GitHub restriction', cls: 'danger' },
  auth: { label: 'Authentication / permission', cls: 'danger' },
};

/** Classifies a failure so it is never shown as a bare "merge failed". */
export function categorizeError(e: FriendlyError): { category: MergeIssueCategory; hint: string } {
  if (['protected-branch', 'repository-rules', 'default-branch-delete'].includes(e.code)) {
    return { category: 'github-restriction', hint: 'GitHub enforces branch protection / rulesets here. Git Baba never bypasses them — merge into a new branch and open a pull request instead.' };
  }
  if (['auth-failed', 'permission-denied', 'ssh-auth', 'ssh-passphrase', 'auth-input', 'repo-mismatch', 'account-mismatch', 'session-required', 'session-expired', 'forbidden'].includes(e.code)) {
    return { category: 'auth', hint: 'Check the authentication method and that this account / app may write to the repository.' };
  }
  if (['push-rejected', 'diverged', 'publish-unverified', 'no-upstream'].includes(e.code)) {
    return { category: 'remote', hint: 'The remote changed since your last fetch. Fetch & re-check, then try again.' };
  }
  if (['conflict', 'unresolved'].includes(e.code)) return { category: 'git-conflict', hint: 'Resolve the conflicts in the Conflicts tab.' };
  if (['local-changes', 'operation-in-progress'].includes(e.code)) return { category: 'working-tree', hint: 'Commit or stash your changes, or finish the current operation.' };
  if (e.code === 'unrelated-histories') return { category: 'history', hint: 'Tick "Merge anyway" or prepare a merge branch for a pull request.' };
  return { category: 'remote', hint: '' };
}

type Mode = 'direct' | 'bridge';

interface Props {
  repoId: string;
  source: string;
  target: string;
  initialMode?: Mode;
  onClose: () => void;
  onDone: () => void;
  /** Called when a merge branch was published (so a pull-request form can switch to it). */
  onBridgeReady?: (bridge: string) => void;
  /** Reports the merge outcome (used by the multi-branch merge queue to stop on conflicts). */
  onResult?: (result: BranchMergeResult) => void;
  /** Position in a multi-branch merge queue, shown in the title. */
  queue?: { index: number; total: number };
  /** Opened from the simple Merge window, where the mode (direct / new branch + PR) was already chosen: hide those choices. */
  decided?: boolean;
}

/** Detect → Explain → Fix → Re-check → Merge or open a pull request. */
export function MergeBranchesDialog({ repoId, source, target, initialMode = 'direct', onClose, onDone, onBridgeReady, onResult, queue, decided }: Props) {
  const { setRepoTab, setPrDraft, toast, activeRepo, showError, selectRepo } = useApp();
  // GitHub opens its in-app pull request; other providers open theirs on the website; plain Git servers have none.
  const prov = activeRepo?.provider && activeRepo.provider.id !== 'github' ? activeRepo.provider : null;
  const provNewPull = prov ? providerLinks(prov).newPull : null;
  const canPull = !prov || !!(providerInfo(prov.id).features.pullRequests && providerLinks(prov).pulls);
  const [preview, setPreview] = useState<BranchMergePreview | null>(null);
  const [error, setError] = useState<FriendlyError | null>(null);
  const [busy, setBusy] = useState<string | null>(null);
  const [mode, setMode] = useState<Mode>(initialMode);
  const [bridge, setBridge] = useState('');
  const [push, setPush] = useState(true);
  const [returnToCurrent, setReturnToCurrent] = useState(true);
  const [mergeAnyway, setMergeAnyway] = useState(false);
  // Conflicts always stop for the user's decision in the Conflicts tab.
  const strategy: MergeConflictStrategy = 'stop';
  const [result, setResult] = useState<BranchMergeResult | null>(null);
  const [method, setMethod] = useState<MergeMethod>('merge');
  const message = ''; // git's default merge / squash message
  const { auth, resetAuth } = useAuthState();

  const load = useCallback(async () => {
    setError(null);
    try {
      const p = await call('git:mergePreview', { repoId, source, target });
      setPreview(p);
      setPush(!!p.remote);
      setBridge((b) => b || p.suggestedBridge);
    } catch (err) {
      setPreview(null);
      setError(toFriendly(err));
    }
  }, [repoId, source, target]);
  useEffect(() => {
    void load();
  }, [load]);

  // ---- Fixes ----
  const fetchAndRecheck = async () => {
    if (!auth.input) return;
    setBusy('fetch');
    try {
      await call('git:fetch', { repoId, auth: auth.input });
      toast('Fetched the latest remote state — re-checking');
      await load();
    } catch (err) {
      setError(toFriendly(err));
    } finally {
      // One-time secrets (loaded App keys, generated tokens) are consumed; refresh the form.
      if (auth.input?.method === 'github-app') resetAuth();
      setBusy(null);
    }
  };

  const fastForwardTarget = async () => {
    setBusy('ff');
    try {
      const r = await call('git:fastForwardBranch', { repoId, branch: target });
      toast(`${target} moved forward ${r.from.slice(0, 7)} → ${r.to.slice(0, 7)} — re-checking`);
      await load();
    } catch (err) {
      setError(toFriendly(err));
    } finally {
      setBusy(null);
    }
  };

  const openPullRequest = (head: string) => {
    if (prov) {
      const url = provNewPull?.(head.replace(new RegExp(`^${preview?.remote?.name ?? 'origin'}/`), ''), target);
      if (url) void call('shell:openExternal', { url }).catch(showError);
      onDone();
      return;
    }
    setPrDraft({ base: target, head: head.replace(new RegExp(`^${preview?.remote?.name ?? 'origin'}/`), '') });
    onDone();
    setRepoTab('pulls');
  };

  const run = async () => {
    if (!preview || !auth.input) return;
    setBusy('merge');
    setError(null);
    try {
      const r = await call('git:mergeExecute', {
        repoId,
        confirmationId: preview.confirmationId,
        auth: auth.input,
        // Expected conflicts stop the merge before anything could be published, so no sign-in is needed.
        push: mode === 'bridge' ? true : push && !!preview.remote && !preview.predictedConflicts?.length,
        returnToCurrent,
        allowUnrelated: preview.state === 'unrelated' ? mergeAnyway : undefined,
        conflictStrategy: strategy,
        bridge: mode === 'bridge' ? bridge.trim() : undefined,
        method,
        message: method === 'rebase' ? undefined : message.trim() || undefined,
      });
      setResult(r);
      onResult?.(r);
      if (r.bridge && r.pushed) onBridgeReady?.(r.bridge);
    } catch (err) {
      setError(toFriendly(err));
      if (auth.input.method !== 'ssh') resetAuth();
      await load();
    } finally {
      setBusy(null);
    }
  };

  // ---- Result ----
  if (result && !result.pushError) {
    const conflicts = result.outcome === 'conflicts';
    const into = result.bridge ?? target;
    if (conflicts) {
      const n = result.conflicted.length;
      const wt = result.worktreePath;
      // Open the folder where the merge stopped (this one, or the worktree that has the target): its Changes list the conflicts.
      const open = () => {
        onDone();
        if (!wt) return setRepoTab('changes');
        void call('git:worktreeOpen', { repoId, path: wt })
          .then((r) => {
            selectRepo(r.id);
            setRepoTab('changes');
          })
          .catch(showError);
      };
      return <DoneToast text={`${n} file${n === 1 ? '' : 's'} need your decision`} onDone={open} />;
    }
    if (!conflicts) {
      const action =
        result.bridge && result.pushed
          ? { label: 'Open pull request', run: () => openPullRequest(result.bridge!) }
          : !result.pushed && !result.bridge && preview?.remote && preview.currentBranch === target
            ? { label: `Push ${target}`, run: () => window.dispatchEvent(new CustomEvent('gb:repo-dialog', { detail: 'push' })) }
            : undefined;
      return <DoneToast text={`Merged ${source} into ${into}${result.verifiedRemoteOid ? ' · published' : ''}`} action={action} onDone={onDone} />;
    }
    return (
      <ResultCard
        tone={conflicts ? 'warn' : 'ok'}
        title={conflicts ? `${result.conflicted.length} file${result.conflicted.length === 1 ? '' : 's'} need your decision` : <>Merged {source} into {into}</>}
        subtitle={conflicts ? undefined : result.returnedTo ? `You're back on ${result.returnedTo}` : undefined}
        details={result.message}
        chips={[
          <>
            ⎇ {source} → {into}
          </>,
          ...(result.verifiedRemoteOid ? [<>☁ published ✓</>] : []),
          ...(conflicts ? result.conflicted.slice(0, 3).map((f) => (
            <span key={f} className="mono" title={f}>
              ! {f.split('/').pop()}
            </span>
          )) : []),
        ]}
        sha={conflicts ? null : result.newOid}
        actions={[
          ...(conflicts ? [{ label: 'Resolve conflicts', primary: true, run: () => (onDone(), setRepoTab('conflicts')) }] : []),
          ...(result.bridge && result.pushed ? [{ label: '⇄ Open pull request', title: `${result.bridge} → ${target}`, primary: true, run: () => openPullRequest(result.bridge!) }] : []),
          // Merged locally into the branch you are on, not published yet: push it from here.
          ...(!conflicts && !result.pushed && !result.bridge && preview?.remote && preview.currentBranch === target
            ? [{ label: `⬆ Push ${target}`, primary: true, run: () => (onDone(), window.dispatchEvent(new CustomEvent('gb:repo-dialog', { detail: 'push' }))) }]
            : []),
        ]}
        note={`Signed in with ${result.authDescription}`}
        onClose={onDone}
      />
    );
  }

  if (result) {
    const ok = result.outcome !== 'conflicts' && !result.pushError;
    const pe = result.pushError ? categorizeError(result.pushError) : null;
    return (
      <Result title={result.outcome === 'conflicts' ? 'Merge Needs Your Decisions' : ok ? 'Merge Complete' : 'Merged Locally — Publishing Failed'} ok={ok} onDone={onDone}>
        <Snack kind={result.outcome === 'conflicts' || result.pushError ? 'warn' : 'ok'}>
          <span className="icon">{result.outcome === 'conflicts' ? '⚠' : '✓'}</span>
          <div>
            <strong>{result.message}</strong>
            {result.newOid && <div className="small mono muted">{result.bridge ?? target} @ {result.newOid.slice(0, 8)}</div>}
          </div>
        </Snack>
        {result.outcome === 'conflicts' && (
          <>
            <div className="card small mono" style={{ maxHeight: 160, overflow: 'auto' }}>
              {result.conflicted.map((f) => (
                <div key={f}>! {f}</div>
              ))}
            </div>
            <button
              className="btn primary"
              onClick={() => {
                onDone();
                setRepoTab('conflicts');
              }}
            >
              Resolve conflicts now
            </button>
          </>
        )}
        {result.pushError && pe && (
          <>
            <div className="row small mb">
              <span className={`badge ${CATEGORY[pe.category].cls}`}>{CATEGORY[pe.category].label}</span>
              <span className="muted">{pe.hint}</span>
            </div>
            <ErrorPanel error={result.pushError} />
            <p className="small muted">The merge is kept locally — fix this, then ⬆ Push.</p>
            {pe.category === 'github-restriction' && !result.bridge && (
              <button
                className="btn primary"
                onClick={() => {
                  setResult(null);
                  setMode('bridge');
                  void load();
                }}
              >
                ⇄ Use a new branch + pull request
              </button>
            )}
          </>
        )}
        {result.bridge && result.pushed && (
          <button className="btn primary" onClick={() => openPullRequest(result.bridge!)}>
            ⇄ Open pull request
          </button>
        )}
      </Result>
    );
  }

  const issues = preview?.issues ?? [];
  const blockers = issues.filter((i) => i.severity === 'blocker' && !(i.fix === 'merge-anyway' && mergeAnyway));
  const needsConflictChoice = !!preview?.predictedConflicts?.length;
  const bridgeInvalid = mode === 'bridge' && !/^[A-Za-z0-9._/-]+$/.test(bridge.trim());
  const canRun = !!preview && preview.state !== 'up-to-date' && blockers.length === 0 && !bridgeInvalid && (mode === 'direct' || !!preview.remote);
  // A pull request needs the source on GitHub: a local branch with a remote counterpart, or a remote branch itself.
  const sourceOnRemote = !!preview?.sourceRemote?.exists || (!!preview && !preview.sourceRemote && preview.source.includes('/'));

  const fixButton = (i: MergeIssue) => {
    switch (i.fix) {
      case 'fetch':
        return (
          <button className="btn sm" disabled={!auth.input || !!busy} title={auth.input ? '' : 'Choose an authentication method first'} onClick={fetchAndRecheck}>
            {busy === 'fetch' ? 'Fetching…' : 'Fetch & re-check'}
          </button>
        );
      case 'fast-forward-target':
        return (
          <button className="btn sm primary" disabled={!!busy} onClick={fastForwardTarget}>
            {busy === 'ff' ? 'Updating…' : `Fix: update ${target} from remote`}
          </button>
        );
      case 'commit-or-stash':
        return (
          <button
            className="btn sm"
            onClick={() => {
              onClose();
              setRepoTab('changes');
            }}
          >
            Go to Changes
          </button>
        );
      case 'bridge-pr':
        return (
          <button className="btn sm" onClick={() => setMode('bridge')}>
            Use a merge branch &amp; pull request
          </button>
        );
      default:
        return null;
    }
  };

  const shape =
    preview?.state === 'fast-forward' ? 'fast-forward' : preview?.state === 'merge' ? `diverged · ${preview.targetOnly} on ${target}` : preview?.state === 'unrelated' ? 'no common history' : preview?.state === 'up-to-date' ? 'up to date' : '';
  const ready = !!preview && issues.length === 0 && preview.state !== 'up-to-date';
  const ffOnly = method === 'merge' && preview?.state === 'fast-forward';
  const desc = ffOnly ? `No merge commit needed — ${target} just moves forward.` : LOCAL_METHOD[method];

  return (
    <Modal
      title={`${queue ? `Step ${queue.index + 1} of ${queue.total} · ` : ''}Merge`}
      size="narrow"
      onClose={onClose}
      locked={!!busy}
      working={busy === 'merge' ? <Working icon="⤵" from={source} to={mode === 'bridge' ? bridge : target} label={method === 'rebase' ? 'Rebasing' : method === 'squash' ? 'Squashing' : 'Merging'} /> : busy === 'fetch' ? <Working icon="↻" from="☁ remote" to="⎇ local" label="Fetching" /> : null}
      footer={
        <Footer
          auth={auth}
          busy={busy === 'merge'}
          disabled={!canRun || !!busy}
          label={needsConflictChoice ? 'Resolve conflicts' : `${method === 'squash' ? 'Squash' : method === 'rebase' ? 'Rebase' : 'Merge'}${mode === 'bridge' ? ' & publish branch' : ` into ${target}`}`}
          busyLabel={needsConflictChoice ? 'Opening conflicts…' : 'Merging…'}
          onCancel={onClose}
          onRun={run}
        />
      }
    >
      {error &&
        (() => {
          const c = categorizeError(error);
          return (
            <>
              <div className="row small mb">
                <span className={`badge ${CATEGORY[c.category].cls}`}>{CATEGORY[c.category].label}</span>
                {c.hint && <span className="muted">{c.hint}</span>}
              </div>
              <ErrorPanel error={error} onAction={(a: ErrorAction) => (a === 'review-auth' ? resetAuth() : a === 'retry' ? void load() : undefined)} available={['review-auth', 'retry']} onSwitched={() => { resetAuth(); void load(); }} />
            </>
          );
        })()}
      {!preview && !error && <Spinner label="Checking both branches…" />}
      {preview && (
        <div className="bmx">
          <div className="bmx-head">
            <div className="bmx-pills">
              <span className="bmx-pill" title={preview.sourceOid}>{source}</span>
              <span className="bmx-arrow">→</span>
              <span className="bmx-pill" title={preview.targetOid}>{mode === 'bridge' ? bridge || target : target}</span>
            </div>
            <div className="bmx-meta">
              {preview.sourceOnly} commit{preview.sourceOnly === 1 ? '' : 's'} · {preview.files.length} file{preview.files.length === 1 ? '' : 's'}
              {preview.account && <> · as {preview.account.login}</>}
              {' · '}
              {needsConflictChoice ? <span className="bmx-warn">● {preview.predictedConflicts!.length} conflict{preview.predictedConflicts!.length === 1 ? '' : 's'}</span> : ready || blockers.length === 0 ? <span className="bmx-ok">● Ready</span> : preview.state === 'up-to-date' ? <span className="bmx-ok">● Up to date</span> : <span className="bmx-warn">● {blockers.length ? 'Needs a fix' : 'Check below'}</span>}
              {shape && preview.state !== 'up-to-date' && <span className={preview.state === 'unrelated' ? 'bmx-warn' : 'bmx-ok'}> · {shape}</span>}
            </div>
          </div>

          {issues.filter((i) => i.id !== 'conflicts').map((i) => (
            <Snack key={i.id} kind={i.severity === 'blocker' ? (i.fix === 'merge-anyway' && mergeAnyway ? 'warn' : 'danger') : i.severity === 'warning' ? 'warn' : 'info'}>
              <span className="icon">{i.severity === 'blocker' ? '⛔' : i.severity === 'warning' ? '⚠' : 'ℹ'}</span>
              <div className="grow">
                <strong>{i.title}</strong>
                <div>{i.explanation}</div>
                {i.id === 'conflicts' && preview.predictedConflicts && (
                  <div className="mono" style={{ fontSize: 'var(--fs-xs)', maxHeight: 90, overflow: 'auto', margin: '4px 0' }}>
                    {preview.predictedConflicts.map((f) => (
                      <div key={f}>! {f}</div>
                    ))}
                  </div>
                )}
                {i.fix === 'merge-anyway' && (
                  <label className="check">
                    <input type="checkbox" checked={mergeAnyway} onChange={(e) => setMergeAnyway(e.target.checked)} />
                    <span>
                      <strong>Merge anyway</strong> — join the two histories
                    </span>
                  </label>
                )}
                {fixButton(i) && <div className="row mt">{fixButton(i)}</div>}
              </div>
            </Snack>
          ))}

          {!decided && (
            <div className="bmx-seg" role="radiogroup" aria-label="Where to merge">
              <button role="radio" aria-checked={mode === 'direct'} className={mode === 'direct' ? 'on' : ''} onClick={() => setMode('direct')}>
                Into {target}
              </button>
              <button role="radio" aria-checked={mode === 'bridge'} className={mode === 'bridge' ? 'on' : ''} disabled={!preview.remote} onClick={() => setMode('bridge')} title={`${target} stays untouched`}>
                New branch + PR
              </button>
            </div>
          )}
          {mode === 'bridge' && !decided && (
            <div className="field">
              <input value={bridge} onChange={(e) => setBridge(e.target.value)} spellCheck={false} aria-label="New branch name" />
              {bridgeInvalid && <div className="small text-danger">Use letters, digits, “.”, “_”, “-” and “/”.</div>}
            </div>
          )}

          {preview.state !== 'up-to-date' && (
            <>
              <div className="bmx-seg" role="radiogroup" aria-label="Merge method">
                {(['merge', 'squash', 'rebase'] as MergeMethod[]).map((m) => {
                  const off = m === 'rebase' && preview.state === 'unrelated';
                  return (
                    <button key={m} role="radio" aria-checked={method === m} className={method === m ? 'on' : ''} disabled={off} onClick={() => setMethod(m)} title={off ? 'No common history to rebase onto' : METHOD_TEXT[m][0]}>
                      {m === 'merge' ? 'Merge' : m === 'squash' ? 'Squash' : 'Rebase'}
                    </button>
                  );
                })}
              </div>
              <div className="bmx-desc">{desc}</div>
            </>
          )}


          {!decided && (preview.remote || preview.currentBranch) && (
            <div className="bmx-opts">
              {mode === 'direct' && preview.remote && (
                <label className="check small">
                  <input type="checkbox" checked={push} onChange={(e) => setPush(e.target.checked)} /> Publish {target}
                </label>
              )}
              {preview.currentBranch && (mode === 'bridge' || preview.currentBranch !== target) && (
                <label className="check small">
                  <input type="checkbox" checked={returnToCurrent} onChange={(e) => setReturnToCurrent(e.target.checked)} /> Back to {preview.currentBranch}
                </label>
              )}
              {canPull && preview.state !== 'unrelated' && preview.state !== 'up-to-date' && sourceOnRemote && (
                <button className="link small" onClick={() => openPullRequest(source)}>
                  {prov?.id === 'gitlab' ? 'Merge request' : 'Pull request'} instead{prov ? ' ↗' : ''}
                </button>
              )}
            </div>
          )}
        </div>
      )}
    </Modal>
  );
}
