import { useState } from 'react';
import type { GhRepoContext, PrDetails } from '../../../../shared/github';
import { Avatar, relTime } from '../../../components/github/common';
import { call } from '../../../services/api';
import { useApp } from '../../../state/AppState';

/** Five-block "+/−" bar, as GitHub shows next to a diff. */
export function DiffStat({ add, del }: { add: number; del: number }) {
  const total = add + del;
  const green = total ? Math.round((add / total) * 5) : 0;
  return (
    <span className="diffstat" title={`${add} additions, ${del} deletions`}>
      <span className="text-ok">+{add.toLocaleString()}</span> <span className="text-danger">−{del.toLocaleString()}</span>{' '}
      {Array.from({ length: 5 }, (_, i) => (
        <i key={i} className={!total ? '' : i < green ? 'add' : 'del'} />
      ))}
    </span>
  );
}

function stateOf(pr: PrDetails): { cls: string; label: string } {
  if (pr.state === 'MERGED') return { cls: 'merged', label: 'Merged' };
  if (pr.state === 'CLOSED') return { cls: 'closed', label: 'Closed' };
  if (pr.isDraft) return { cls: 'draft', label: 'Draft' };
  return { cls: 'open', label: 'Open' };
}

const REVIEW_DOT: Record<string, [string, string]> = {
  APPROVED: ['ok', 'approved'],
  CHANGES_REQUESTED: ['danger', 'requested changes'],
  COMMENTED: ['info', 'commented'],
  DISMISSED: ['idle', 'review dismissed'],
  PENDING: ['idle', 'review requested'],
};

/** Reviewers with their latest state; a re-requested reviewer is waiting again. */
export function reviewersOf(pr: PrDetails) {
  const latest = new Map(pr.latestReviews.map((r) => [r.author, r.state]));
  return [...new Set([...pr.latestReviews.map((r) => r.author), ...pr.requestedReviewers])].map((login) => ({
    login,
    state: pr.requestedReviewers.includes(login) ? 'PENDING' : latest.get(login) ?? 'PENDING',
  }));
}

interface Props {
  repoId: string;
  pr: PrDetails;
  ctx: GhRepoContext;
  onRefresh: () => void;
  onBack: () => void;
  /** The primary action on the right (Review changes / Finish review). */
  action?: React.ReactNode;
}

/** Compact header: back · title · #n · state, then author · branches, reviewers and the review button on the right. */
export function PrHero({ repoId, pr, ctx, onRefresh, onBack, action }: Props) {
  const { toast, showError } = useApp();
  const [editing, setEditing] = useState<string | null>(null);
  const [saving, setSaving] = useState(false);
  const st = stateOf(pr);
  const headLabel = `${pr.headRepository && pr.headRepository !== `${ctx.owner}/${ctx.name}` ? `${pr.headRepository}:` : ''}${pr.headRefName}`;
  const people = reviewersOf(pr);

  const saveTitle = async () => {
    if (editing === null || !editing.trim() || editing.trim() === pr.title) return setEditing(null);
    setSaving(true);
    try {
      await call('gh:prEdit', { repoId, number: pr.number, title: editing.trim() });
      toast('Title updated');
      setEditing(null);
      onRefresh();
    } catch (err) {
      showError(err);
    } finally {
      setSaving(false);
    }
  };

  return (
    <header className="pdv-head fade-in">
      <div className="pdv-row">
        <button className="pdv-back" onClick={onBack} title="Back to pull requests" aria-label="Back">
          <svg viewBox="0 0 24 24" width="18" height="18" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
            <path d="M15 6l-6 6 6 6" />
          </svg>
        </button>
        {editing !== null ? (
          <input
            className="pdv-title-input"
            value={editing}
            onChange={(e) => setEditing(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === 'Enter') void saveTitle();
              if (e.key === 'Escape') setEditing(null);
            }}
            onBlur={() => !saving && void saveTitle()}
            disabled={saving}
            autoFocus
            maxLength={256}
          />
        ) : (
          <h1 className={`pdv-title ${pr.viewerCanUpdate ? 'editable' : ''}`} onDoubleClick={() => pr.viewerCanUpdate && setEditing(pr.title)} title={pr.viewerCanUpdate ? 'Double-click to edit' : pr.title}>
            <span className="ellipsis">{pr.title}</span>
            <span className="pdv-num">#{pr.number}</span>
          </h1>
        )}
        <span className={`pdv-state ${st.cls}`}>{st.label}</span>
        <span className="spacer" />
        {people.length > 0 && (
          <span className="pdv-faces">
            {people.map((p) => {
              const [cls, what] = REVIEW_DOT[p.state] ?? REVIEW_DOT.PENDING;
              return (
                <span key={p.login} className={`pdv-face ${cls}`} title={`${p.login} · ${what}`}>
                  <Avatar login={p.login} size={26} />
                  <i />
                </span>
              );
            })}
          </span>
        )}
        {action}
      </div>
      <div className="pdv-row pdv-meta">
        <Avatar login={pr.author?.login} size={18} />
        <strong>{pr.author?.login ?? 'ghost'}</strong>
        <span className="muted">· {relTime(pr.createdAt)}</span>
        <span className="pdv-branch head" title="Compare branch">
          {headLabel}
        </span>
        <span className="muted">→</span>
        <span className="pdv-branch" title="Base branch">
          {pr.baseRefName}
        </span>
        <button className="pdv-icon" title="Copy branch name" onClick={() => void call('app:copyText', { text: pr.headRefName }).then(() => toast('Branch name copied'), showError)}>
          <svg viewBox="0 0 24 24" width="13" height="13" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
            <rect x="9" y="9" width="11" height="11" rx="2" />
            <path d="M5 15V5a1 1 0 0 1 1-1h10" />
          </svg>
        </button>
        {pr.viewerCanUpdate && editing === null && (
          <button className="pdv-icon" title="Edit title" onClick={() => setEditing(pr.title)}>
            ✎
          </button>
        )}
      </div>
    </header>
  );
}
