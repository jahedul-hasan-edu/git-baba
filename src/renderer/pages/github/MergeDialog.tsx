import { useEffect, useState, type ReactNode } from 'react';
import type { MergeAuthInput, MergeMethod, MergeResult, PreMergeReport, RequirementState } from '../../../shared/github';
import type { FriendlyError } from '../../../shared/types';
import { ErrorPanel } from '../../components/ErrorPanel';
import { Modal, Working } from '../../components/ui/Modal';
import { ResultCard } from '../../components/ResultCard';
import { SignInRequired } from '../../components/SignInRequired';
import { DoneToast } from '../../components/DoneToast';
import { call, toFriendly } from '../../services/api';
import { useApp } from '../../state/AppState';
import { Notice } from '../../components/ui/Notice';
import { Button } from '../../components/ui/Button';
import { Icon } from '../../components/ui/Icon';
import { Loading } from '../../components/ui/Loading';

const ICON: Record<RequirementState, [ReactNode, string]> = {
  passed: [<Icon name="ok" />, 'text-ok'],
  failed: [<Icon name="close" />, 'text-danger'],
  pending: [<Icon name="dot" filled />, 'text-warn'],
  warning: [<Icon name="warn" />, 'text-warn'],
  info: [<Icon name="info" />, 'muted'],
};

export const METHOD_TEXT: Record<MergeMethod, [string, string]> = {
  merge: ['Create a merge commit', 'All commits are added to the base branch via a merge commit.'],
  squash: ['Squash and merge', 'The commits are combined into one commit on the base branch.'],
  rebase: ['Rebase and merge', 'The commits are rebased and added to the base branch individually.'],
};

interface Props {
  repoId: string;
  number: number;
  onClose: () => void;
  onMerged: (r: MergeResult) => void;
  /** Method picked before opening (the merge bar's split button); otherwise the repository default. */
  initialMethod?: MergeMethod;
}

/**
 * Pre-merge validation → method → authentication → explicit confirmation → merge.
 * The merge button is never disabled by failing requirements: GitHub decides, and its
 * actual response (success or the real reason for refusal) is shown.
 */
export function MergeDialog({ repoId, number, onClose, onMerged, initialMethod }: Props) {
  const { repos } = useApp();
  const repo = repos.find((r) => r.id === repoId);
  /** "Sign in as" saved for the repository: merge with it, nothing to choose. */
  const saved = repo?.settings.signIn?.others;
  const [report, setReport] = useState<PreMergeReport | null>(null);
  const [loadError, setLoadError] = useState<FriendlyError | null>(null);
  const [method, setMethod] = useState<MergeMethod>('merge');
  const [title, setTitle] = useState('');
  const [message, setMessage] = useState('');
  /** null = automatic (open when a requirement failed). */
  const [checksOpen, setChecksOpen] = useState<boolean | null>(null);
  const [showBody, setShowBody] = useState(false);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<FriendlyError | null>(null);
  const [result, setResult] = useState<MergeResult | null>(null);

  const load = async () => {
    setLoadError(null);
    setReport(null);
    try {
      const r = await call('gh:preMerge', { repoId, number });
      setReport(r);
      setMethod(initialMethod ?? r.defaultMethod);
      setTitle(`${r.title} (#${r.prNumber})`);
    } catch (err) {
      setLoadError(toFriendly(err));
    }
  };

  useEffect(() => {
    void load();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [repoId, number]);

  // Merging uses the repository's saved "Sign in as" only.
  const appReady = !!saved;

  const merge = async () => {
    if (!report) return;
    setBusy(true);
    setError(null);
    const authInput: MergeAuthInput = { method: 'configured' };
    try {
      const r = await call('gh:merge', { repoId, number, method, sha: report.headOid, title: method === 'rebase' ? undefined : title, message: method === 'rebase' ? undefined : message, auth: authInput, confirmed: true });
      setResult(r);
      onMerged(r);
    } catch (err) {
      const f = toFriendly(err);
      setError(f);
      if (f.code === 'head-changed') void load();
    } finally {
      setBusy(false);
    }
  };

  if (result?.merged) {
    const pull = { label: 'Pull into local', run: () => window.dispatchEvent(new CustomEvent('gb:repo-dialog', { detail: 'pull' })) };
    return <DoneToast text={`Merged #${number} into ${report?.baseRefName ?? 'the base branch'}`} action={pull} onDone={onClose} />;
  }
  if (result) {
    const gh = repo?.github;
    return (
      <ResultCard
        tone={result.merged ? 'ok' : 'warn'}
        title={result.merged ? <>Merged #{number} into {report?.baseRefName ?? 'the base branch'}</> : 'Merge not completed'}
        subtitle={result.merged ? METHOD_TEXT[method][0] : result.message}
        chips={report ? [<><Icon name="branch" size={14} /> {report.headRefName} → {report.baseRefName}</>] : []}
        sha={result.sha}
        actions={[
          ...(result.merged ? [{ label: <><Icon name="down" size={14} /> Pull into local</>, primary: true, run: () => (onClose(), window.dispatchEvent(new CustomEvent('gb:repo-dialog', { detail: 'pull' }))) }] : []),
          ...(gh ? [{ label: <>View on GitHub <Icon name="external" size={14} /></>, run: () => void call('shell:openExternal', { url: `https://github.com/${gh.owner}/${gh.repo}/pull/${number}` }).catch(() => undefined) }] : []),
        ]}
        note={`Signed in with ${result.authDescription}. Your local copy updates when you pull.`}
        onClose={onClose}
      />
    );
  }

  const failed = report?.requirements.filter((r) => r.state === 'failed') ?? [];
  const passed = report?.requirements.filter((r) => r.state === 'passed').length ?? 0;
  const total = report?.requirements.length ?? 0;
  const showChecks = checksOpen ?? failed.length > 0;
  const canMerge = !!report && !busy && appReady && report.state === 'OPEN';
  const as = saved === 'app' ? 'GitHub App' : `@${report?.account ?? ''}`;
  return (
    <Modal
      title={`Merge pull request #${number}`}
      onClose={onClose}
      locked={busy}
      working={busy && report ? <Working icon={<Icon name="merge" />} from={report.headRefName} to={report.baseRefName} label="Merging on GitHub" /> : null}
      footer={
        <>
          <span className="small muted grow ellipsis mg-sum">
            {report ? (
              <>
                {METHOD_TEXT[method][0]} · <strong>{report.headRefName}</strong> → <strong>{report.baseRefName}</strong> as {as}
              </>
            ) : null}
          </span>
          <button className="btn cancel" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <Button variant={failed.length ? 'danger' : 'main'} solid={failed.length > 0} disabled={!canMerge} busy={busy} onClick={merge}>
            {failed.length ? 'Merge anyway' : 'Merge'}
          </Button>
        </>
      }
    >
      {loadError && <ErrorPanel error={loadError} onAction={() => load()} available={['retry']} />}
      {!report && !loadError && <Loading size="sm" label="Checking the current GitHub state" />}
      {report && (
        <div className="mg">
          <div className="mg-flow">
            <span className="mg-pr">#{report.prNumber}</span>
            <strong className="ellipsis grow" title={report.title}>
              {report.title}
            </strong>
            <span className="mg-branches mono">
              {report.headRefName} <span className="mg-arrow">⟶</span> {report.baseRefName}
            </span>
            <span className="mono small muted" title="The exact commit that will be merged">
              @{report.headOid.slice(0, 7)}
            </span>
          </div>
          {report.state === 'MERGED' && <Notice tone="ok">This pull request is already merged.</Notice>}
          {report.state === 'CLOSED' && <Notice tone="danger">This pull request is closed. Reopen it before merging.</Notice>}

          {/* Readiness: one compact meter; details on demand (open automatically when something failed). */}
          <button className={`mg-meter ${failed.length ? 'bad' : passed === total ? 'good' : 'mid'}`} onClick={() => setChecksOpen(!showChecks)} aria-expanded={showChecks}>
            <span className="mg-dots">
              {report.requirements.map((r) => (
                <i key={r.id} className={r.state} title={`${r.label}: ${r.state}`} />
              ))}
            </span>
            <span className="grow">
              {failed.length ? `${failed.length} requirement${failed.length === 1 ? '' : 's'} not met` : `${passed}/${total} checks passed`}
              {report.rules.length ? ` · ${report.rules.length} branch rule${report.rules.length === 1 ? '' : 's'}` : ''}
            </span>
            <span className="muted small">{showChecks ? 'Hide ▴' : 'Details ▾'}</span>
          </button>
          {showChecks && (
            <div className="mg-checks">
              {report.requirements.map((r) => (
                <div key={r.id} className="mg-check">
                  <span className={ICON[r.state][1]}>{ICON[r.state][0]}</span>
                  <strong>{r.label}</strong>
                  <span className="small muted grow">{r.detail}</span>
                </div>
              ))}
              {report.rules.map((r, i) => (
                <div key={`rule-${i}`} className="mg-check">
                  <span className="muted">§</span>
                  <span className="badge info">{r.source}</span>
                  <span className="small grow">{r.description}</span>
                </div>
              ))}
              {!report.rulesReadable && <div className="small muted">Branch rules could not be read with this account; GitHub still enforces them.</div>}
              {failed.length > 0 && <div className="small text-warn">You can still try — GitHub has the final say.</div>}
            </div>
          )}

          <div className="mg-methods" role="radiogroup" aria-label="Merge method">
            {(['merge', 'squash', 'rebase'] as MergeMethod[]).map((m) => (
              <button
                key={m}
                role="radio"
                aria-checked={method === m}
                className={`mg-method ${method === m ? 'on' : ''}`}
                disabled={!report.mergeMethods[m]}
                onClick={() => setMethod(m)}
                title={report.mergeMethods[m] ? METHOD_TEXT[m][1] : 'Not allowed in this repository’s settings.'}
              >
                <MethodGlyph m={m} />
                <span>{m === 'merge' ? 'Merge commit' : m === 'squash' ? 'Squash' : 'Rebase'}</span>
              </button>
            ))}
          </div>
          <div className="small muted mg-method-desc">{METHOD_TEXT[method][1]}</div>

          {method !== 'rebase' && (
            <div className="mg-msg">
              <input value={title} onChange={(e) => setTitle(e.target.value)} aria-label="Commit message" placeholder="Commit message" />
              {showBody || message ? (
                <textarea rows={2} value={message} onChange={(e) => setMessage(e.target.value)} placeholder="Extended description (optional)" />
              ) : (
                <button className="cc-addbody" onClick={() => setShowBody(true)}>
                  <Icon name="plus" size={14} /> Add description
                </button>
              )}
            </div>
          )}

          {saved ? (
            <div className="mg-as">
              <span className="small muted">Merge as</span>
              <span className="sia-saved">{saved === 'app' ? <><Icon name="bot" size={14} /> GitHub App</> : <><Icon name="user" size={14} /> {report.account}</>}</span>
            </div>
          ) : (
            <SignInRequired onOpen={onClose} />
          )}

          {error && <ErrorPanel error={error} />}
        </div>
      )}
    </Modal>
  );
}

/** Tiny history diagrams for the three merge methods. */
export function MethodGlyph({ m }: { m: MergeMethod | 'ff' }) {
  const dot = (x: number, y: number, k: string) => <circle key={k} cx={x} cy={y} r="2.6" />;
  return (
    <svg className="mg-glyph" viewBox="0 0 44 20" width="44" height="20" aria-hidden>
      <path d="M2 14 H42" className="base" />
      {m === 'merge' && (
        <>
          <path d="M8 14 C12 4, 18 4, 22 4 H28 C32 4, 34 10, 36 14" className="side" />
          {[dot(8, 14, 'a'), dot(22, 4, 'b'), dot(28, 4, 'c'), dot(36, 14, 'd')]}
        </>
      )}
      {m === 'squash' && (
        <>
          <path d="M8 14 C12 4, 16 4, 20 4 H24" className="side ghost" />
          {[dot(8, 14, 'a'), dot(34, 14, 'b')]}
          <rect x="30" y="10" width="8" height="8" rx="2" className="sq" />
        </>
      )}
      {m === 'rebase' && <>{[dot(8, 14, 'a'), dot(20, 14, 'b'), dot(28, 14, 'c'), dot(36, 14, 'd')]}</>}
      {m === 'ff' && (
        <>
          <path d="M26 6 H34 M31 3 L34 6 L31 9" className="side" />
          {[dot(8, 14, 'a'), dot(20, 14, 'b'), dot(34, 14, 'c')]}
        </>
      )}
    </svg>
  );
}
