import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import type { DraftReviewComment, GhRepoContext, MergeMethod, PrCommit, PrDetails, PrFilesResult, RepoMetadata, ReviewEvent, TimelineEvent } from '../../../shared/github';
import type { CommitDetails, FriendlyError } from '../../../shared/types';
import { DiffViewer } from '../../components/DiffViewer';
import { ErrorPanel } from '../../components/ErrorPanel';
import { relTime, useGh, useMutation } from '../../components/github/common';
import { Markdown } from '../../components/Markdown';
import { Modal } from '../../components/ui/Modal';
import { ConfirmDialog } from '../../components/ui/ConfirmDialog';
import { call, toFriendly } from '../../services/api';
import { useApp } from '../../state/AppState';
import { BrowserSignIn } from '../../components/github/BrowserSignIn';
import { MergeDialog } from './MergeDialog';
import { PrFiles, ThreadView } from './PrFiles';
import { ChecksSecurity } from './pr/ChecksSecurity';
import { CommitsTimeline } from './pr/CommitsTimeline';
import { MergeBar } from './pr/MergeStatusPanel';
import { PrHero } from './pr/PrHero';
import { Notice } from '../../components/ui/Notice';
import { useTopLayer } from '../../components/ui/useTopLayer';
import { Button } from '../../components/ui/Button';
import { Tabs } from '../../components/ui/Tabs';
import { Menu, MenuItem } from '../../components/ui/Menu';
import { Badge } from '../../components/ui/Badge';
import { Avatar } from '../../components/ui/Avatar';
import { BabaMini } from '../../components/ui/Baba';
import { Icon } from '../../components/ui/Icon';
import { Loading } from '../../components/ui/Loading';

/** Markdown body for descriptions and comments; links open in the browser, never in the app window. */
function MdBody({ text, empty = 'No description provided.' }: { text: string; empty?: string }) {
  if (!text.trim()) return <div className="muted small" style={{ fontStyle: 'italic' }}>{empty}</div>;
  return <Markdown source={text} onLink={(href) => /^https?:\/\//i.test(href) && void call('shell:openExternal', { url: href }).catch(() => undefined)} />;
}

type Tab = 'conversation' | 'commits' | 'checks' | 'files';

interface Props {
  repoId: string;
  ctx: GhRepoContext;
  metadata: RepoMetadata | null;
  number: number;
  onBack: () => void;
  onMetadataChanged: () => void;
}

export function PrDetail({ repoId, ctx, metadata, number, onBack }: Props) {
  const { bump } = useApp();
  const [commitOpen, setCommitOpen] = useState<PrCommit | null>(null);
  const [checksCommit, setChecksCommit] = useState<string | null>(null);
  const details = useGh(() => call('gh:prDetails', { repoId, number }), [repoId, number]);
  const [tab, setTab] = useState<Tab>('conversation');
  const [pending, setPendingState] = useState<DraftReviewComment[]>([]);
  const setPending = useCallback((fn: (p: DraftReviewComment[]) => DraftReviewComment[]) => setPendingState(fn), []);
  const [reviewOpen, setReviewOpen] = useState(false);
  const [mergeOpen, setMergeOpen] = useState<MergeMethod | null>(null);
  const [closeConfirm, setCloseConfirm] = useState<'closed' | 'open' | null>(null);
  const [files, setFiles] = useState<PrFilesResult | null>(null);
  const { run } = useMutation();
  const rerun = useMutation();
  const pr0 = details.data;
  const failedN = pr0?.checksSummary.failed ?? 0;
  // The failing checks by name (for the timeline and the merge bar) and the runs Re-run restarts.
  const checks = useGh(() => (pr0 && failedN ? call('gh:refChecks', { repoId, ref: pr0.headRefOid, prNumber: number }) : Promise.resolve(null)), [repoId, number, pr0?.headRefOid, failedN]);
  const failing = (checks.data?.checks ?? []).filter((c) => c.status === 'failed');

  if (details.error) {
    return (
      <div className="content">
        <button className="btn sm ghost mb" onClick={onBack}>
          ← Pull requests
        </button>
        <ErrorPanel error={details.error} onAction={() => details.reload()} available={['retry']} />
        {['not-found', 'forbidden', 'pat-permission', 'session-required', 'session-expired'].includes(details.error.code) && (
          <div className="card mt" style={{ maxWidth: 560 }}>
            <BrowserSignIn repoId={repoId} onDone={() => void details.reload()} compact />
          </div>
        )}
      </div>
    );
  }
  const pr = details.data;
  if (!pr) return <div className="content"><Loading fill label="Loading pull request" /></div>;

  const refresh = () => void details.reload();
  const refreshAll = () => {
    void details.reload();
    bump();
  };
  const perms = pr.permissions;
  const rerunFailed = () =>
    void rerun
      .run(async () => {
        const runs = [...new Set(failing.map((c) => c.runId).filter((x): x is number => x != null))];
        if (!runs.length) throw new Error('These checks are not GitHub Actions runs — re-run them where they ran.');
        for (const runId of runs) await call('gh:runAction', { repoId, runId, action: 'rerun-failed', confirmed: true });
      }, 'Re-run requested')
      .then(() => void checks.reload());

  return (
    <div className="pdv">
      <div className="pdv-top">
        <PrHero
          repoId={repoId}
          pr={pr}
          ctx={ctx}
          onRefresh={refreshAll}
          onBack={onBack}
        />

        <Tabs<Tab>
          className="pdv-tabs"
          label="Pull request"
          value={tab}
          onChange={setTab}
          items={[
            { id: 'conversation', label: 'Conversation', count: pr.comments },
            { id: 'commits', label: 'Commits', count: pr.commits },
            { id: 'checks', label: 'Checks', count: pr.checksSummary.total, mark: pr.checksSummary.failed > 0 ? 'danger' : pr.checksSummary.pending > 0 ? 'warn' : undefined },
            { id: 'files', label: 'Files', count: pr.changedFiles },
          ]}
        >
          {pr.state === 'OPEN' && (
              <button className={`pdv-review ${pending.length ? 'has' : ''}`} onClick={() => setReviewOpen(true)} title={pending.length ? `Finish review (${pending.length} pending)` : 'Review changes'} aria-label="Review changes">
                <svg viewBox="0 0 24 24" width="16" height="16" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
                  <path d="M2.5 12s3.5-6.5 9.5-6.5S21.5 12 21.5 12 18 18.5 12 18.5 2.5 12 2.5 12Z" />
                  <path d="m9.5 12 1.8 1.8L15 10" />
                </svg>
                <span className="pdv-review-l">Review</span>
                {pending.length > 0 && <span className="pdv-review-n">{pending.length}</span>}
              </button>
            )}
        </Tabs>
      </div>

      <OverlayScroll>
        <div className="pdv-body">
          {tab === 'files' && <PrFiles repoId={repoId} pr={pr} onFilesLoaded={setFiles} />}
          {tab === 'conversation' && (
            <Conversation
              repoId={repoId}
              pr={pr}
              failing={failing.map((c) => c.name)}
              rerunBusy={rerun.busy}
              onRerun={rerunFailed}
              onChanged={refresh}
              onCloseReopen={(s) => setCloseConfirm(s)}
              onShowChecks={() => setTab('checks')}
            />
          )}
          {tab === 'commits' && (
            <CommitsTimeline
              repoId={repoId}
              pr={pr}
              onOpen={setCommitOpen}
              onChecks={(oid) => {
                setChecksCommit(oid);
                setTab('checks');
              }}
            />
          )}
          {tab === 'checks' && <ChecksSecurity repoId={repoId} pr={pr} metadata={metadata} canWrite={perms.canWrite} initialCommit={checksCommit} onChanged={refresh} />}
        </div>
      </OverlayScroll>

        <MergeBar
          repoId={repoId}
          pr={pr}
          ctx={ctx}
          failing={failing.map((c) => c.name)}
          rerunBusy={rerun.busy}
          onRerun={rerunFailed}
          onMerge={setMergeOpen}
          onRefresh={refresh}
          onShowChecks={() => setTab('checks')}
        />


      {reviewOpen && (
        <ReviewSubmitDialog
          repoId={repoId}
          pr={pr}
          pending={pending}
          files={files}
          onRemove={(c) => setPending((p) => p.filter((x) => x !== c))}
          onClose={() => setReviewOpen(false)}
          onSubmitted={() => {
            setPendingState([]);
            setReviewOpen(false);
            refresh();
          }}
        />
      )}
      {commitOpen && <CommitModal repoId={repoId} oid={commitOpen.oid} message={commitOpen.message} prUrl={pr.url} onClose={() => setCommitOpen(null)} />}
      {mergeOpen && (
        <MergeDialog
          repoId={repoId}
          number={number}
          initialMethod={mergeOpen}
          onClose={() => {
            setMergeOpen(null);
            refresh();
          }}
          onMerged={() => {
            refresh();
            bump();
          }}
        />
      )}
      {closeConfirm && (
        <ConfirmDialog
          title={closeConfirm === 'closed' ? 'Close pull request' : 'Reopen pull request'}
          explanation={closeConfirm === 'closed' ? <>Closes #{number} without merging. It can be reopened later.</> : <>Reopens #{number}.</>}
          impact="No code is merged, pushed or deleted."
          confirmLabel={closeConfirm === 'closed' ? 'Close pull request' : 'Reopen pull request'}
          working={closeConfirm === 'closed' ? 'Closing the pull request' : 'Reopening the pull request'}
          onCancel={() => setCloseConfirm(null)}
          onConfirm={async () => {
            await run(() => call('gh:prState', { repoId, number, state: closeConfirm, confirmed: true }), closeConfirm === 'closed' ? 'Pull request closed' : 'Pull request reopened');
            setCloseConfirm(null);
            refresh();
          }}
        />
      )}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Conversation
// ---------------------------------------------------------------------------

/** A comment card's ⋯ menu (Edit). */
function MoreMenu({ items }: { items: [string, () => void][] }) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLSpanElement>(null);
  useTopLayer(open, () => setOpen(false), ref);
  if (!items.length) return null;
  return (
    <span className="pdv-more-wrap" ref={ref}>
      <button className="pdv-icon" aria-label="More" onClick={() => setOpen((o) => !o)}>
        <Icon name="more" size={14} />
      </button>
      {open && (
        <Menu label="More" onMouseDown={(e) => e.stopPropagation()} onClick={() => setOpen(false)}>
          {items.map(([l, fn]) => (
            <MenuItem key={l} onClick={fn}>
              {l}
            </MenuItem>
          ))}
        </Menu>
      )}
    </span>
  );
}

type Item = { kind: 'event'; e: TimelineEvent; i: number } | { kind: 'commits'; list: Extract<TimelineEvent, { type: 'commit' }>[]; i: number };

/** Consecutive pushed commits read as one "pushed N commits" entry. */
function groupTimeline(events: TimelineEvent[]): Item[] {
  const out: Item[] = [];
  events.forEach((e, i) => {
    const last = out[out.length - 1];
    if (e.type === 'commit') {
      if (last?.kind === 'commits') last.list.push(e);
      else out.push({ kind: 'commits', list: [e], i });
    } else out.push({ kind: 'event', e, i });
  });
  return out;
}

function CommitGroup({ list, author }: { list: Extract<TimelineEvent, { type: 'commit' }>[]; author: string }) {
  const [all, setAll] = useState(false);
  const shown = all ? list : list.slice(-3).reverse();
  return (
    <div className="pdv-item pdv-event">
      <span className="pdv-node"><Icon name="up" size={14} /></span>
      <div className="grow">
        <div className="pdv-event-line">
          <strong>{author}</strong> pushed {list.length} commit{list.length === 1 ? '' : 's'} <span className="muted">· {relTime(list[list.length - 1].at)}</span>
        </div>
        <ul className="pdv-commits">
          {shown.map((c) => (
            <li key={c.oid}>
              <span className="mono pdv-sha">{c.oid.slice(0, 7)}</span>
              <span className="ellipsis">{c.message}</span>
            </li>
          ))}
        </ul>
        {list.length > 3 && (
          <button className="pdv-link" onClick={() => setAll((a) => !a)}>
            {all ? 'Show less' : `Show all ${list.length}`}
          </button>
        )}
      </div>
    </div>
  );
}

function Conversation({
  repoId,
  pr,
  failing,
  rerunBusy,
  onRerun,
  onChanged,
  onCloseReopen,
  onShowChecks,
}: {
  repoId: string;
  pr: PrDetails;
  failing: string[];
  rerunBusy: boolean;
  onRerun: () => void;
  onChanged: () => void;
  onCloseReopen: (s: 'closed' | 'open') => void;
  onShowChecks: () => void;
}) {
  const { activeAccount } = useApp();
  const [comment, setComment] = useState('');
  const [editBody, setEditBody] = useState<string | null>(null);
  const [editing, setEditing] = useState<{ id: number; body: string } | null>(null);
  const { busy, run } = useMutation();
  const unresolved = pr.reviewThreads.filter((t) => !t.isResolved);
  const s = pr.checksSummary;

  const post = async () => {
    if (!comment.trim()) return;
    const r = await run(() => call('gh:prComment', { repoId, number: pr.number, body: comment }));
    if (r !== undefined) {
      setComment('');
      onChanged();
    }
  };

  const editor = (value: string, set: (v: string) => void, cancel: () => void, save: () => void, label: string, rows = 4) => (
    <div className="inline-composer">
      <textarea rows={rows} value={value} onChange={(e) => set(e.target.value)} autoFocus />
      <div className="row">
        <span className="spacer" />
        <button className="btn sm cancel" onClick={cancel}>
          Cancel
        </button>
        <button className="btn sm primary" disabled={busy || !value.trim()} onClick={save}>
          {label}
        </button>
      </div>
    </div>
  );

  return (
    <div className="pdv-tl">
      <div className="pdv-item">
        <span className="pdv-node av">
          <Avatar name={pr.author?.login} size={28} />
        </span>
        <div className="pdv-card grow">
          <div className="pdv-card-head">
            <strong>{pr.author?.login ?? 'ghost'}</strong>
            <span className="muted small">{relTime(pr.createdAt)}</span>
            <span className="spacer" />
            {editBody === null && <MoreMenu items={pr.viewerCanUpdate ? [['Edit description', () => setEditBody(pr.body)]] : []} />}
          </div>
          <div className="pdv-card-body">
            {editBody !== null
              ? editor(editBody, setEditBody, () => setEditBody(null), () => void run(() => call('gh:prEdit', { repoId, number: pr.number, body: editBody }), 'Description updated').then((r) => r !== undefined && (setEditBody(null), onChanged())), 'Update description', 8)
              : <MdBody text={pr.body} />}
          </div>
        </div>
      </div>

      {groupTimeline(pr.timeline).map((it) => {
        if (it.kind === 'commits') return <CommitGroup key={it.i} list={it.list} author={it.list[0].author} />;
        const e = it.e;
        if (e.type === 'comment') {
          const c = e.comment;
          return (
            <div key={it.i} className="pdv-item">
              <span className="pdv-node av">
                <Avatar name={c.author?.login} size={28} />
              </span>
              <div className="pdv-card grow">
                <div className="pdv-card-head">
                  <strong>{c.author?.login ?? 'ghost'}</strong>
                  <span className="muted small">
                    {relTime(c.createdAt)}
                    {c.updatedAt !== c.createdAt ? ' · edited' : ''}
                  </span>
                  <span className="spacer" />
                  {editing?.id !== c.databaseId && <MoreMenu items={c.viewerCanUpdate ? [['Edit', () => setEditing({ id: c.databaseId, body: c.body })]] : []} />}
                </div>
                <div className="pdv-card-body">
                  {editing?.id === c.databaseId
                    ? editor(editing.body, (b) => setEditing({ id: c.databaseId, body: b }), () => setEditing(null), () => void run(() => call('gh:prEditComment', { repoId, kind: 'issue', databaseId: c.databaseId, body: editing.body }), 'Comment updated').then((r) => r !== undefined && (setEditing(null), onChanged())), 'Update comment')
                    : <MdBody text={c.body} empty="(empty)" />}
                </div>
              </div>
            </div>
          );
        }
        if (e.type === 'review') {
          const look = e.state === 'APPROVED' ? ['ok', <Icon name="ok" />, 'approved these changes'] : e.state === 'CHANGES_REQUESTED' ? ['danger', <Icon name="close" />, 'requested changes'] : e.state === 'DISMISSED' ? ['', <Icon name="block" />, 'review was dismissed'] : ['', <Icon name="eye" />, 'reviewed'];
          return (
            <div key={it.i} className="pdv-item pdv-event">
              <span className={`pdv-node ${look[0]}`}>{look[1]}</span>
              <div className="grow">
                <div className="pdv-event-line">
                  <strong>{e.author?.login ?? 'ghost'}</strong> {look[2]} <span className="muted">· {relTime(e.at)}</span>
                </div>
                {e.body && (
                  <div className="pdv-card pdv-card-body mt-s">
                    <MdBody text={e.body} />
                  </div>
                )}
              </div>
            </div>
          );
        }
        if (e.type === 'commit') return null;
        return (
          <div key={it.i} className="pdv-item pdv-event">
            <span className="pdv-node"><Icon name="commit" size={14} /></span>
            <div className="pdv-event-line grow">
              <strong>{e.actor ?? 'someone'}</strong> {e.text} <span className="muted">· {relTime(e.at)}</span>
            </div>
          </div>
        );
      })}

      {pr.reviewThreads.length > 0 && (
        <div className="pdv-item">
          <span className={`pdv-node ${unresolved.length ? 'warn' : ''}`}><Icon name="comment" size={14} /></span>
          <div className="pdv-card grow">
            <div className="pdv-card-head">
              <strong>Review conversations</strong>
              <Badge>{pr.reviewThreads.length}</Badge>
              {unresolved.length > 0 && <span className="badge warn">{unresolved.length} unresolved</span>}
            </div>
            <div className="pdv-card-body">
              {pr.reviewThreads.map((t) => (
                <ThreadView key={t.id} repoId={repoId} pr={pr} thread={t} onChanged={onChanged} />
              ))}
            </div>
          </div>
        </div>
      )}

      {pr.state === 'OPEN' && s.failed > 0 && (
        <div className="pdv-item">
          <span className="pdv-node danger"><Icon name="close" size={14} /></span>
          <div className="pdv-alert grow">
            <span className="grow">
              <strong>{failing.length ? failing.slice(0, 2).join(', ') + (failing.length > 2 ? ` +${failing.length - 2}` : '') : `${s.failed} check${s.failed === 1 ? '' : 's'}`}</strong> failed
            </span>
            <button className="btn sm" onClick={onShowChecks}>
              Details
            </button>
            <Button size="sm" busy={rerunBusy} onClick={onRerun}>
              Re-run
            </Button>
          </div>
        </div>
      )}

      <div className="pdv-item">
        <span className="pdv-node av">
          <Avatar name={activeAccount?.login} size={28} />
        </span>
        <div className="pdv-card pdv-composer grow">
          <textarea rows={3} value={comment} onChange={(e) => setComment(e.target.value)} onKeyDown={(e) => (e.ctrlKey || e.metaKey) && e.key === 'Enter' && void post()} placeholder="Write a comment…" />
          <div className="pdv-composer-foot">
            <span className="small muted">Markdown · Ctrl+Enter</span>
            <span className="spacer" />
            {pr.viewerCanUpdate && pr.state !== 'MERGED' && (
              <button className={`btn sm ${pr.state === 'OPEN' ? 'danger' : ''}`} onClick={() => onCloseReopen(pr.state === 'OPEN' ? 'closed' : 'open')}>
                {pr.state === 'OPEN' ? 'Close pull request' : 'Reopen pull request'}
              </button>
            )}
            <button className="btn sm primary" disabled={busy || !comment.trim()} onClick={() => void post()}>
              Comment
            </button>
          </div>
        </div>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Commits
// ---------------------------------------------------------------------------

function CommitModal({ repoId, oid, message, prUrl, onClose }: { repoId: string; oid: string; message: string; prUrl: string; onClose: () => void }) {
  const [details, setDetails] = useState<CommitDetails | null>(null);
  const [error, setError] = useState<FriendlyError | null>(null);
  useEffect(() => {
    let live = true;
    call('graph:commit', { repoId, hash: oid })
      .then((d) => live && setDetails(d))
      .catch((err) => live && setError(toFriendly(err)));
    return () => {
      live = false;
    };
  }, [repoId, oid]);
  return (
    <Modal title={`Commit ${oid.slice(0, 7)}`} size="lg" onClose={onClose} footer={<button className="btn" onClick={onClose}>Close</button>}>
      <pre className="commit-body">{message}</pre>
      {!details && !error && <Loading size="sm" label="Reading the commit from your local repository" />}
      {error && (
        <Notice
          tone="info"
          action={
            <button className="btn sm" onClick={() => call('shell:openExternal', { url: `${prUrl}/commits/${oid}` }).catch(() => undefined)}>
              View on GitHub
            </button>
          }
        >
          This commit is not in your local repository yet (fetch the branch to see its diff here).
        </Notice>
      )}
      {details && (
        <>
          <div className="small muted mb">
            {details.files.length} file(s) · <span className="text-ok">+{details.additions}</span> <span className="text-danger">−{details.deletions}</span> · {details.author} {new Date(details.date).toLocaleString()}
          </div>
          {details.diffs.map((d) => (
            <div key={d.newPath + d.oldPath} className="file-card">
              <DiffViewer diff={d} />
            </div>
          ))}
        </>
      )}
    </Modal>
  );
}


// ---------------------------------------------------------------------------
// Review submission
// ---------------------------------------------------------------------------

function ReviewSubmitDialog({
  repoId,
  pr,
  pending,
  files,
  onRemove,
  onClose,
  onSubmitted,
}: {
  repoId: string;
  pr: PrDetails;
  pending: DraftReviewComment[];
  files: PrFilesResult | null;
  onRemove: (c: DraftReviewComment) => void;
  onClose: () => void;
  onSubmitted: () => void;
}) {
  const own = pr.viewerDidAuthor;
  const [event, setEvent] = useState<ReviewEvent>(own ? 'COMMENT' : 'APPROVE');
  const [body, setBody] = useState('');
  const [error, setError] = useState<FriendlyError | null>(null);
  const [busy, setBusy] = useState(false);
  const empty = event !== 'APPROVE' && !body.trim() && pending.length === 0;
  const s = pr.checksSummary;

  const submit = async () => {
    setBusy(true);
    setError(null);
    try {
      await call('gh:prSubmitReview', { repoId, number: pr.number, commitId: files?.headOid ?? pr.headRefOid, event, body, comments: pending, confirmed: true });
      onSubmitted();
    } catch (err) {
      setError(toFriendly(err));
    } finally {
      setBusy(false);
    }
  };

  const KINDS: [ReviewEvent, ReactNode, string, string][] = [
    ['COMMENT', <Icon name="comment" />, 'Comment', ''],
    ['APPROVE', <Icon name="ok" />, 'Approve', 'ok'],
    ['REQUEST_CHANGES', <Icon name="close" />, 'Request changes', 'danger'],
  ];

  return (
    <Modal
      title="Review"
      onClose={onClose}
      busy={busy}
      working="Sending the review"
      footer={
        <>
          <span className="grow" />
          <button className="btn" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <Button variant={event === 'REQUEST_CHANGES' ? 'danger' : 'main'} solid={event === 'REQUEST_CHANGES'} icon={event === 'APPROVE' && <Icon name="ok" />} busy={busy} disabled={empty} onClick={submit}>
            {event === 'APPROVE' ? 'Approve' : event === 'REQUEST_CHANGES' ? 'Request changes' : 'Submit'}
          </Button>
        </>
      }
    >
      {error && <ErrorPanel error={error} />}
      <div className="rvw">
        <div className="rvw-chips">
          <Badge className="mono" title="Reviewed commit"><Icon name="commit" size={14} /> {(files?.headOid ?? pr.headRefOid).slice(0, 7)}</Badge>
          <Badge title="Changed files"><Icon name="file" size={14} /> {pr.changedFiles}</Badge>
          {s.total > 0 && (
            <Badge tone={s.failed ? 'danger' : s.pending ? 'warn' : 'ok'} title={`${s.passed} passed · ${s.failed} failed · ${s.pending} pending`}>
              {s.failed ? <><Icon name="close" size={14} /> {s.failed}</> : s.pending ? <><BabaMini /> {s.pending}</> : <><Icon name="ok" size={14} /> {s.passed}</>}
            </Badge>
          )}
          {pending.length > 0 && <Badge tone="info"><Icon name="edit" size={14} /> {pending.length}</Badge>}
        </div>

        <div className="rvw-kinds" role="radiogroup" aria-label="Review type">
          {KINDS.map(([v, icon, label, tone]) => {
            const off = own && v !== 'COMMENT';
            return (
              <button key={v} role="radio" aria-checked={event === v} className={`rvw-kind ${tone} ${event === v ? 'on' : ''}`} disabled={off} title={off ? 'Not allowed on your own pull request' : label} onClick={() => setEvent(v)}>
                <span className="rvw-ico">{icon}</span>
                {label}
              </button>
            );
          })}
        </div>

        <textarea className="rvw-text" rows={5} value={body} onChange={(e) => setBody(e.target.value)} onKeyDown={(e) => (e.ctrlKey || e.metaKey) && e.key === 'Enter' && !empty && !busy && void submit()} placeholder={event === 'APPROVE' ? 'Optional note' : 'Write your review…'} autoFocus />

        {pending.length > 0 && (
          <div className="rvw-pending">
            {pending.map((c, i) => (
              <div key={i} className="rvw-p">
                <span className="mono muted ellipsis">
                  {c.path.split('/').pop()}
                  {c.line ? `:${c.line}` : ''}
                </span>
                <span className="grow ellipsis">{c.body}</span>
                <button className="pdv-icon" onClick={() => onRemove(c)} aria-label="Remove">
                  <Icon name="close" size={14} />
                </button>
              </div>
            ))}
          </div>
        )}
      </div>
    </Modal>
  );
}

/**
 * The page's scroller with an overlay thumb instead of the native scrollbar: no gutter, no gap. The thumb fades
 * in while scrolling or hovering the right edge, and can be dragged.
 */
function OverlayScroll({ children }: { children: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  const thumb = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const el = box.current;
    const th = thumb.current;
    if (!el || !th) return;
    let hide = 0;
    const place = (show: boolean) => {
      const { scrollHeight: sh, clientHeight: ch, scrollTop: st } = el;
      if (sh <= ch + 1) return void (th.style.opacity = '0');
      const h = Math.max(32, (ch / sh) * ch);
      th.style.height = `${h}px`;
      th.style.transform = `translate3d(0, ${(st / (sh - ch)) * (ch - h)}px, 0)`;
      if (show) {
        th.style.opacity = '1';
        window.clearTimeout(hide);
        hide = window.setTimeout(() => !th.matches(':hover, .drag') && (th.style.opacity = '0'), 900);
      }
    };
    let raf = 0;
    const onScroll = () => {
      if (raf) return;
      raf = requestAnimationFrame(() => {
        raf = 0;
        place(true);
      });
    };
    const ro = new ResizeObserver(() => place(false));
    ro.observe(el);
    for (const c of el.children) ro.observe(c);
    el.addEventListener('scroll', onScroll, { passive: true });
    const down = (e: PointerEvent) => {
      e.preventDefault();
      const y0 = e.clientY;
      const t0 = el.scrollTop;
      const ratio = el.scrollHeight / el.clientHeight;
      th.classList.add('drag');
      const move = (ev: PointerEvent) => (el.scrollTop = t0 + (ev.clientY - y0) * ratio);
      const up = () => {
        th.classList.remove('drag');
        window.removeEventListener('pointermove', move);
        window.removeEventListener('pointerup', up);
        place(true);
      };
      window.addEventListener('pointermove', move);
      window.addEventListener('pointerup', up);
    };
    th.addEventListener('pointerdown', down);
    place(false);
    return () => {
      ro.disconnect();
      el.removeEventListener('scroll', onScroll);
      th.removeEventListener('pointerdown', down);
      window.clearTimeout(hide);
      cancelAnimationFrame(raf);
    };
  }, []);
  return (
    <div className="pdv-scrollwrap">
      <div className="pdv-scroll" ref={box}>
        {children}
      </div>
      <div ref={thumb} className="pdv-thumb" aria-hidden />
    </div>
  );
}
