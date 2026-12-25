import { useRef, useEffect, useMemo, useState } from 'react';
import type { FileDiff, FriendlyError, PullPreview, PullResult, PullStrategy, SecurityFinding } from '../../shared/types';
import { DiffViewer } from '../components/DiffViewer';
import { ErrorPanel } from '../components/ErrorPanel';
import { ResultCard } from '../components/ResultCard';
import { Modal, Working } from '../components/ui/Modal';
import { MethodGlyph } from '../pages/github/MergeDialog';
import { SecurityReportView } from '../components/SecurityReportView';
import { call, toFriendly } from '../services/api';
import { logError } from '../services/errorLog';
import { CONFIGURED } from '../services/configuredAuth';
import { useApp } from '../state/AppState';import { DoneToast } from '../components/DoneToast';
import { Tabs } from '../components/ui/Tabs';
import { Icon } from '../components/ui/Icon';
import { Loading } from '../components/ui/Loading';


interface Props {
  repoId: string;
  onClose: () => void;
  onDone: (result: PullResult | null) => void;
  /**
   * Direct pull: fetch and integrate in one go, without the review step (fast-forward when possible,
   * otherwise a merge). If the security scan flags anything, it still stops on the review.
   */
  direct?: boolean;
}

type Step = 'auth' | 'fetching' | 'review' | 'pulling' | 'result';

const STRATEGIES: [PullStrategy, 'ff' | 'merge' | 'rebase', string, string][] = [
  ['ff-only', 'ff', 'Fast-forward', 'Move your branch forward. Stops if you have your own new commits.'],
  ['merge', 'merge', 'Merge', 'Join both sides with a merge commit.'],
  ['rebase', 'rebase', 'Rebase', 'Replay your unpushed commits on top.'],
];

/** Pull = fetch → scan → review → explicit confirmation → integrate the exact reviewed commit. */
export function PullDialog({ repoId, onClose, onDone, direct = false }: Props) {
  const { toast } = useApp();
  const [step, setStep] = useState<Step>('auth');
  const auth = CONFIGURED;
  const [preview, setPreview] = useState<PullPreview | null>(null);
  const [strategy, setStrategy] = useState<PullStrategy>('ff-only');
  const [ack, setAck] = useState(false);
  const [tab, setTab] = useState<'security' | 'commits' | 'files'>('commits');
  const [selected, setSelected] = useState<FileDiff | null>(null);
  const [error, setError] = useState<FriendlyError | null>(null);
  const [result, setResult] = useState<PullResult | null>(null);
  /** Stays hidden until the fetch shows there is something to review: an up-to-date pull never opens it. */
  const [shown, setShown] = useState(false);
  /** Files each incoming commit touches, to show a finding on the commit that brought it in. */
  const [commitFiles, setCommitFiles] = useState<Map<string, Set<string>>>(new Map());

  useEffect(() => {
    if (!preview || !preview.report.findings.length) return;
    let live = true;
    const repo = repoId;
    void Promise.all(
      preview.commits.slice(0, 200).map((c) =>
        call('graph:commit', { repoId: repo, hash: c.hash })
          .then((d) => [c.hash, new Set(d.files.flatMap((f) => (f.oldPath ? [f.path, f.oldPath] : [f.path])))] as const)
          .catch(() => [c.hash, new Set<string>()] as const),
      ),
    ).then((rows) => live && setCommitFiles(new Map(rows)));
    return () => {
      live = false;
    };
  }, [preview, repoId]);

  // Newest commit that touches the file gets the finding; if none is known, the newest commit does.
  const findingsByCommit = useMemo(() => {
    const out = new Map<string, SecurityFinding[]>();
    if (!preview || !preview.commits.length) return out;
    for (const f of preview.report.findings) {
      const hit = preview.commits.find((c) => commitFiles.get(c.hash)?.has(f.file)) ?? preview.commits[0];
      out.set(hit.hash, [...(out.get(hit.hash) ?? []), f]);
    }
    return out;
  }, [preview, commitFiles]);

  const fetchAndReview = async () => {
    if (!auth.input) return;
    setStep('fetching');
    setError(null);
    try {
      const p = await call('pull:prepare', { repoId, auth: auth.input });
      if (p.upToDate) {
        await call('pull:cancel', { repoId, reviewId: p.reviewId }).catch(() => undefined);
        toast(`Already up to date — ${p.branch} has everything from ${p.upstream}`);
        onClose();
        return;
      }
      setShown(true);
      setPreview(p);
      const strat: PullStrategy = p.canFastForward ? 'ff-only' : 'merge';
      setStrategy(strat);
      setTab('commits');
      setSelected(p.files[0] ?? null);
      // Direct pull: integrate straight away unless the scan flagged something.
      if (direct && p.report.status === 'NO_ISSUES_DETECTED') {
        setStep('pulling');
        try {
          setResult(await call('pull:execute', { repoId, reviewId: p.reviewId, strategy: strat, acknowledgedRisk: false }));
          setStep('result');
        } catch (err) {
          setError(toFriendly(err));
          setPreview(null);
          setStep('auth');
        }
        return;
      }
      setStep('review');
    } catch (err) {
      // Signs in with the configured sign-in only: a failure is a warning, not a choice.
      const friendly = toFriendly(err);
      logError('Pull', friendly);
      toast(`Pull didn't go through — ${friendly.title.replace(/\.$/, '')}. Check Security & access.`, 'warning');
      onClose();
    }
  };

  // Starts straight away with the configured sign-in — once (React runs mount effects twice in development).
  const started = useRef(false);
  useEffect(() => {
    if (started.current) return;
    started.current = true;
    if (!direct) toast('Checking for changes…', 'info');
    void fetchAndReview();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  const cancel = async () => {
    if (preview && step === 'review') await call('pull:cancel', { repoId, reviewId: preview.reviewId }).catch(() => undefined);
    onClose();
  };

  const pull = async () => {
    if (!preview) return;
    setStep('pulling');
    setError(null);
    try {
      setResult(await call('pull:execute', { repoId, reviewId: preview.reviewId, strategy, acknowledgedRisk: ack }));
      setStep('result');
    } catch (err) {
      setError(toFriendly(err));
      setStep('auth');
      setPreview(null);
    }
  };

  const openFile = (path: string) => {
    setTab('files');
    setSelected(preview?.files.find((f) => f.newPath === path || f.oldPath === path) ?? null);
  };

  if (!shown) return null;

  const needsAck = !!preview && preview.report.status !== 'NO_ISSUES_DETECTED';

  if (step === 'result' && result) {
    const conflicts = result.outcome === 'conflicts';
    const n = preview?.commits.length ?? 0;
    const titles: Record<string, string> = {
      'fast-forward': `Pulled ${n} commit${n === 1 ? '' : 's'}`,
      merged: `Merged ${n} incoming commit${n === 1 ? '' : 's'}`,
      rebased: 'Rebased onto the remote',
      'up-to-date': 'Already up to date',
      conflicts: 'The pull stopped on conflicts',
    };
    if (!conflicts) return <DoneToast text={titles[result.outcome] ?? 'Pull finished'} onDone={() => onDone(result)} />;
    return (
      <ResultCard
        tone={conflicts ? 'warn' : 'ok'}
        title={titles[result.outcome] ?? 'Pull finished'}
        subtitle={conflicts || result.outcome === 'up-to-date' ? undefined : result.message}
        chips={preview ? [<><Icon name="cloud" size={14} /> {preview.upstream} → <Icon name="branch" size={14} /> {preview.branch}</>] : []}
        details={conflicts || result.outcome === 'up-to-date' ? result.message : undefined}
        sha={conflicts ? null : preview?.targetOid}
        actions={conflicts ? [{ label: 'Resolve conflicts', primary: true, run: () => onDone(result) }] : []}
        onClose={() => onDone(result)}
      />
    );
  }

  const flags = preview?.report.findings.length ?? 0;
  const busy = step === 'fetching' || step === 'pulling';

  const footer =
    step === 'auth' || step === 'fetching' ? (
      <>
        <span className="grow" />
        <button className="btn cancel" onClick={onClose} disabled={step === 'fetching'}>
          Cancel
        </button>
        <button className="btn primary" onClick={fetchAndReview} disabled={!auth.input || step === 'fetching'}>
          {direct ? 'Pull' : 'Fetch & review'}
        </button>
      </>
    ) : (
      <>
        {preview && !preview.upToDate && (
          <div className="prx-methods" role="radiogroup" aria-label="How to bring the changes in">
            {STRATEGIES.map(([value, glyph, label, desc]) => {
              const off = value === 'ff-only' && !preview.canFastForward;
              return (
                <button key={value} role="radio" aria-checked={strategy === value} className={`prx-method ${strategy === value ? 'on' : ''}`} disabled={off || busy} title={off ? 'Your branch has its own new commits' : desc} onClick={() => setStrategy(value)}>
                  <MethodGlyph m={glyph} />
                  <span>{label}</span>
                </button>
              );
            })}
          </div>
        )}
        <span className="grow" />
        {needsAck && (
          <label className="prx-ack">
            <input type="checkbox" checked={ack} onChange={(e) => setAck(e.target.checked)} disabled={busy} />
            <span>
              Reviewed {flags} flag{flags === 1 ? '' : 's'}
            </span>
          </label>
        )}
        <button className="btn cancel" onClick={cancel} disabled={step === 'pulling'}>
          Cancel
        </button>
        <button className={`btn ${preview?.report.status === 'REVIEW_REQUIRED' ? 'danger solid' : 'primary'}`} onClick={pull} disabled={step === 'pulling' || (needsAck && !ack) || !preview || preview.upToDate}>
          Pull
        </button>
      </>
    );

  const working =
    step === 'fetching' ? (
      <Working icon={<Icon name="search" />} from={<><Icon name="cloud" size={14} /> remote</>} to={<><Icon name="shield" size={14} /> scan</>} label="Fetching & scanning" />
    ) : step === 'pulling' && preview ? (
      <Working icon={<Icon name="down" />} from={<><Icon name="cloud" size={14} /> {preview.upstream}</>} to={<><Icon name="branch" size={14} /> {preview.branch}</>} label="Pulling" />
    ) : null;
  const status = preview?.report.status;
  const dot = status === 'REVIEW_REQUIRED' ? 'danger' : status === 'REVIEW_RECOMMENDED' ? 'warn' : '';

  const title = preview ? (
    <span className="prx-title">
      Pull <code className="prx-up">{preview.upstream}</code> into <span className="prx-br">{preview.branch}</span>
    </span>
  ) : (
    'Pull'
  );

  // Fetch & scan → Review → Pull, as three bars.
  const phase = { auth: 0, fetching: 0, review: 1, pulling: 2, result: 3 }[step];
  const bars: [string, string | undefined][] = [
    ['Fetch & scan', phase > 0 ? 'done' : step === 'fetching' ? 'running' : undefined],
    ['Review', undefined],
    ['Pull', step === 'pulling' ? 'running' : undefined],
  ];
  const fmtDate = (d: string) => new Date(d).toLocaleDateString(undefined, { month: 'short', day: 'numeric' });

  return (
    <Modal title={title} onClose={cancel} size="lg" locked={busy} footer={footer} working={working}>
      <div className="prx-steps">
        {bars.map(([label, detail], i) => (
          <div key={label} className={`prx-step ${i < phase ? 'done' : i === phase ? 'on' : ''} ${error && i === 0 ? 'failed' : ''}`}>
            <span className="prx-bar" />
            <span className="prx-label">
              {label}
              {detail && <> · {detail}</>}
            </span>
          </div>
        ))}
      </div>
      {error && <ErrorPanel error={error} onAction={(a) => a === 'retry' && void fetchAndReview()} available={['retry']} />}

      {(step === 'auth' || step === 'fetching') && (
        <div className="pl-auth">
          {step === 'fetching' && <Loading size="sm" />}
          <div className="pl-safe">
            {direct ? <><Icon name="shield" size={14} /> Fetches and updates your branch in one step; it stops for review only if the security scan flags something.</> : <><Icon name="shield" size={14} /> Your files stay untouched until you confirm the reviewed changes.</>}
          </div>
        </div>
      )}

      {(step === 'review' || step === 'pulling') && preview && (
        <div className="pl prx">
          {preview.upToDate ? (
            <div className="bm-ready small">
              <span className="text-ok"><Icon name="ok" size={14} /></span> Already up to date — {preview.branch} has everything from {preview.upstream}.
            </div>
          ) : (
            <>
              {(preview.localChangeCount > 0 || preview.unrelated) && (
                <div className="pu-chips">
                  {preview.localChangeCount > 0 && (
                    <span className="pu-chip warn" title="Git stops rather than overwrite them">
                      <Icon name="edit" size={14} /> {preview.localChangeCount} uncommitted file{preview.localChangeCount === 1 ? '' : 's'}
                    </span>
                  )}
                  {preview.unrelated && (
                    <span className="pu-chip warn" title="Usually the remote was created with its own first commit (README or license). Merge joins both histories; files on both sides with different content become conflicts.">
                      <Icon name="warn" size={14} /> No shared history — use Merge
                    </span>
                  )}
                </div>
              )}

              <Tabs
                label="What you pull"
                value={tab}
                onChange={setTab}
                items={[
                  { id: 'commits', label: 'Commits', count: preview.commits.length },
                  { id: 'files', label: 'Files', count: preview.files.length },
                  { id: 'security', label: 'Security', count: flags, mark: flags > 0 ? dot || 'ok' : undefined },
                ]}
              />

              {tab === 'security' && <SecurityReportView report={preview.report} onOpenFile={openFile} />}
              {tab === 'commits' && (
                <ol className="prx-tl">
                  {preview.commits.map((c, i) => {
                    const found = findingsByCommit.get(c.hash) ?? [];
                    return (
                      <li key={c.hash} className={`prx-c ${i === 0 ? 'head' : ''} ${found.length ? 'flag' : ''}`}>
                        <span className="prx-node" />
                        <div className="prx-body">
                          <div className="prx-row">
                            <span className="prx-subj" title={`${c.subject}\n${c.author}`}>
                              {c.subject}
                            </span>
                            <span className="prx-sha">{c.shortHash}</span>
                          </div>
                          {found.map((f, k) => (
                            <div key={k} className="prx-find">
                              <span className={`prx-sev ${f.severity}`}>{f.severity.toUpperCase()}</span>
                              <span className="prx-find-t" title={f.reason}>
                                {f.title} in{' '}
                                <code>
                                  {f.file}
                                  {f.line != null && `:${f.line}`}
                                </code>
                              </span>
                              <button className="prx-show" onClick={() => openFile(f.file)}>
                                Show
                              </button>
                            </div>
                          ))}
                        </div>
                        <span className="prx-date" title={new Date(c.date).toLocaleString()}>
                          {fmtDate(c.date)}
                        </span>
                      </li>
                    );
                  })}
                  <li className="prx-c base">
                    <span className="prx-node" />
                    <span className="prx-yours">your {preview.branch}</span>
                  </li>
                </ol>
              )}
              {tab === 'files' && (
                <div style={{ display: 'grid', gridTemplateColumns: '260px 1fr', gap: 10, minHeight: 300 }}>
                  <div style={{ maxHeight: 420, overflow: 'auto', borderRight: '1px solid var(--border)' }}>
                    {preview.files.map((f) => {
                      const p = f.status === 'deleted' ? f.oldPath : f.newPath;
                      const flagged = preview.report.flaggedFiles.includes(p);
                      return (
                        <div key={p} className={`file-row ${selected === f ? 'selected' : ''}`} onClick={() => setSelected(f)}>
                          <span className={`kind ${f.status}`}>{f.status[0].toUpperCase()}</span>
                          <span className="path mono">
                            <bdi>{p}</bdi>
                          </span>
                          {flagged && <span className="badge warn">!</span>}
                        </div>
                      );
                    })}
                  </div>
                  <div style={{ maxHeight: 420, overflow: 'auto' }}>
                    <DiffViewer diff={selected} />
                  </div>
                </div>
              )}
            </>
          )}
        </div>
      )}
    </Modal>
  );
}
