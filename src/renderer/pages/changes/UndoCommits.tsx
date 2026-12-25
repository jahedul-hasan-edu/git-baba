import { useEffect, useState } from 'react';
import type { CommitDetails, CommitInfo, ResetPreview } from '../../../shared/types';
import { relative } from '../../components/FileDiffList';
import { Modal } from '../../components/ui/Modal';
import { call } from '../../services/api';
import { useApp } from '../../state/AppState';
import { Notice } from '../../components/ui/Notice';
import { Button } from '../../components/ui/Button';
import { EmptyState } from '../../components/ui/EmptyState';
import { Avatar } from '../../components/ui/Avatar';
import { Icon } from '../../components/ui/Icon';

interface Undone {
  /** Branch tip before the undo — redo moves the branch back here. */
  previousOid: string;
  count: number;
  subjects: string[];
}

interface Props {
  repoId: string;
  /** Outgoing commits, newest first (the commits the push would send). */
  commits: CommitInfo[];
  disabled?: boolean;
  onChanged: () => void;
}

const REDO_KEY = (repoId: string) => `gb.undo.${repoId}`;
export const DRAFT_EVENT = 'gb:draft-restored';

/** Puts a message into the Changes composer draft (only if the draft is empty). */
function restoreDraft(repoId: string, msg: string): boolean {
  try {
    const key = `gb.draft.${repoId}`;
    if ((localStorage.getItem(key) ?? '').trim()) return false;
    localStorage.setItem(key, msg);
  } catch {
    return false;
  }
  window.dispatchEvent(new CustomEvent(DRAFT_EVENT, { detail: { repoId, message: msg } }));
  return true;
}

/**
 * Outgoing commits as a stack you can unwind before pushing: undo the last commit (or several at once)
 * and get their changes back as staged files with the message restored in Changes — then redo if you
 * change your mind. Nothing is pushed; a backup of the branch tip is always kept.
 */
export function UndoCommits({ repoId, commits, disabled, onChanged }: Props) {
  const { toast, showError } = useApp();
  const [hover, setHover] = useState<number | null>(null);
  const [busy, setBusy] = useState(false);
  const [ask, setAsk] = useState<{ upto: number; preview: ResetPreview } | null>(null);
  const [open, setOpen] = useState<string | null>(null);
  const [details, setDetails] = useState<Record<string, CommitDetails>>({});
  const [copied, setCopied] = useState<string | null>(null);

  // Stats for the listed commits (files, +/-), loaded once per commit.
  useEffect(() => {
    let live = true;
    for (const c of commits.slice(0, 12)) {
      if (details[c.hash]) continue;
      void call('graph:commit', { repoId, hash: c.hash })
        .then((d) => live && setDetails((m) => ({ ...m, [c.hash]: d })))
        .catch(() => undefined);
    }
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [repoId, commits]);

  const copyHash = (hash: string) => {
    void navigator.clipboard.writeText(hash).then(() => {
      setCopied(hash);
      setTimeout(() => setCopied((h) => (h === hash ? null : h)), 1200);
    });
  };
  const [stack, setStack] = useState<Undone[]>(() => {
    try {
      return JSON.parse(sessionStorage.getItem(REDO_KEY(repoId)) ?? '[]') as Undone[];
    } catch {
      return [];
    }
  });

  useEffect(() => {
    try {
      sessionStorage.setItem(REDO_KEY(repoId), JSON.stringify(stack));
    } catch {
      /* redo is a convenience for this window */
    }
  }, [stack, repoId]);

  // Undoing commits 0..upto moves the branch to the parent of commit `upto`.
  const start = async (upto: number) => {
    setBusy(true);
    try {
      const d = await call('graph:commit', { repoId, hash: commits[upto].hash });
      const target = d.parents[0];
      if (!target) return toast('The first commit of a repository cannot be undone', 'warning');
      const preview = await call('history:resetPreview', { repoId, hash: target });
      const pushed = preview.leaving.filter((c) => !preview.unpushed.includes(c.hash));
      if (pushed.length || preview.operation) setAsk({ upto, preview });
      else await undo(upto, preview);
    } catch (err) {
      showError(err);
    } finally {
      setBusy(false);
    }
  };

  const undo = async (upto: number, preview: ResetPreview) => {
    setBusy(true);
    try {
      const undone = commits.slice(0, upto + 1);
      const details = await Promise.all(undone.map((c) => call('graph:commit', { repoId, hash: c.hash })));
      const r = await call('history:reset', { repoId, hash: preview.target, mode: 'soft', expectedHead: preview.headOid, confirmed: true });
      const msg =
        details.length === 1
          ? details[0].body
            ? `${details[0].subject}\n\n${details[0].body}`
            : details[0].subject
          : `${details[details.length - 1].subject}\n\n${details
              .slice()
              .reverse()
              .map((d) => `- ${d.subject}`)
              .join('\n')}`;
      const restored = restoreDraft(repoId, msg);
      setStack((s) => [...s, { previousOid: r.previousOid, count: undone.length, subjects: undone.map((c) => c.subject) }]);
      toast(`${undone.length === 1 ? 'Commit' : `${undone.length} commits`} undone — changes are back in Staged${restored ? ', message restored in Changes' : ''}`);
      setAsk(null);
      onChanged();
    } catch (err) {
      showError(err);
    } finally {
      setBusy(false);
    }
  };

  const redo = async () => {
    const last = stack[stack.length - 1];
    if (!last) return;
    setBusy(true);
    try {
      await call('history:undoReset', { repoId, previousOid: last.previousOid, mode: 'soft', wipRef: null, confirmed: true });
      setStack((s) => s.slice(0, -1));
      toast(`Redone: ${last.count === 1 ? last.subjects[0] : `${last.count} commits`} restored`);
      onChanged();
    } catch (err) {
      showError(err);
    } finally {
      setBusy(false);
    }
  };

  const last = stack[stack.length - 1];
  const off = busy || disabled;
  const shown = commits.slice(0, 12);

  return (
    <div className="uc">
      {last && (
        <div className="uc-snack" role="status">
          <span className="uc-snack-ico"><Icon name="undo" size={14} /></span>
          <span className="grow ellipsis" title={last.subjects.join('\n')}>
            Undid {last.count === 1 ? <strong>{last.subjects[0]}</strong> : <strong>{last.count} commits</strong>} — changes are back in Staged
          </span>
          <button className="uc-snack-btn" disabled={off} onClick={redo} title="Put the commit(s) back exactly as they were">
            <Icon name="redo" size={14} /> Redo
          </button>
        </div>
      )}
      <div className="uc-list" onMouseLeave={() => setHover(null)}>
        {commits.length === 0 && (
          <EmptyState icon={<Icon name="ok" />}>{last ? 'No commits to push. Redo above, or commit your staged changes again.' : 'Everything on this branch is already on the remote.'}</EmptyState>
        )}
        {shown.map((c, i) => {
          const covered = hover !== null && i <= hover;
          const d = details[c.hash];
          const isOpen = open === c.hash;
          const toggle = () => setOpen(isOpen ? null : c.hash);
          const maxDelta = Math.max(1, ...(d?.files ?? []).map((f) => f.additions + f.deletions));
          return (
            <div key={c.hash} className={`uc-row ${covered ? 'covered' : ''} ${i === 0 ? 'tip' : ''} ${isOpen ? 'open' : ''}`} onMouseEnter={() => setHover(i)}>
              <span className="uc-rail" />
              <div
                className="uc-main"
                role="button"
                tabIndex={0}
                aria-expanded={isOpen}
                onClick={toggle}
                onKeyDown={(e) => {
                  if (e.key === 'Enter' || e.key === ' ') {
                    e.preventDefault();
                    toggle();
                  }
                }}
                title="Show the files in this commit"
              >
                <Avatar name={c.author} className="uc-avatar" />
                <div className="uc-text">
                  <div className="uc-line">
                    <span className="ellipsis uc-subject" title={c.subject}>
                      {c.subject}
                    </span>
                    {i === 0 && <span className="uc-latest">latest</span>}
                  </div>
                  <div className="uc-meta">
                    <button
                      className="uc-hash mono"
                      onClick={(e) => {
                        e.stopPropagation();
                        copyHash(c.hash);
                      }}
                      title="Copy the full commit hash"
                    >
                      {copied === c.hash ? <><Icon name="ok" size={14} /> copied</> : c.shortHash}
                    </button>
                    <span>{relative(c.date)}</span>
                    {d && (
                      <span className="uc-stat">
                        {d.files.length} file{d.files.length === 1 ? '' : 's'} <b className="text-ok">+{d.additions}</b> <b className="text-danger">−{d.deletions}</b>
                      </span>
                    )}
                  </div>
                </div>
                <span className="uc-chev" aria-hidden>
                  ›
                </span>
              </div>
              <button
                className="uc-undo"
                disabled={off}
                title={i === 0 ? 'Undo this commit — its changes go back to Staged, the message back to the composer' : `Undo the newest ${i + 1} commits — their changes go back to Staged so you can recommit them as one`}
                onClick={() => void start(i)}
              >
                <Icon name="undo" size={14} /> {i === 0 ? 'Undo' : `Undo ${i + 1}`}
              </button>
              {isOpen && (
                <div className="uc-drawer">
                  {d?.body && <p className="uc-body">{d.body}</p>}
                  {!d ? (
                    <div className="small muted">Loading files…</div>
                  ) : d.files.length === 0 ? (
                    <div className="small muted">No file changes.</div>
                  ) : (
                    d.files.map((f) => (
                      <div key={f.path} className="uc-file" title={`${f.status} · ${f.path}`}>
                        <span className={`fx-st ${f.status}`}>{f.status.charAt(0).toUpperCase()}</span>
                        <span className="ellipsis grow">
                          {f.path.includes('/') && <span className="muted">{f.path.slice(0, f.path.lastIndexOf('/') + 1)}</span>}
                          {f.path.split('/').pop()}
                        </span>
                        {f.binary ? (
                          <span className="small muted">binary</span>
                        ) : (
                          <>
                            <span className="uc-fnum text-ok">+{f.additions}</span>
                            <span className="uc-fnum text-danger">−{f.deletions}</span>
                            <span className="uc-bar">
                              <i className="add" style={{ width: `${(f.additions / maxDelta) * 100}%` }} />
                              <i className="del" style={{ width: `${(f.deletions / maxDelta) * 100}%` }} />
                            </span>
                          </>
                        )}
                      </div>
                    ))
                  )}
                </div>
              )}
            </div>
          );
        })}
        {commits.length > 12 && <div className="uc-more small muted">…and {commits.length - 12} older commit{commits.length - 12 === 1 ? '' : 's'}</div>}
      </div>
      {hover !== null && hover > 0 && (
        <div className="uc-tip small muted">
          <strong className="text-warn">{hover + 1} commits</strong> would be undone together — you can redo.
        </div>
      )}

      {ask && (
        <Modal
          title="These commits were already pushed"
          icon={<Icon name="warn" />}
          size="sm"
          alert
          onClose={() => setAsk(null)}
          busy={busy}
          working="Undoing the commits"
          footer={
            <>
              <button className="btn cancel" onClick={() => setAsk(null)} disabled={busy}>
                Cancel
              </button>
              <Button variant="danger" solid busy={busy} disabled={!!ask.preview.operation} onClick={() => void undo(ask.upto, ask.preview)}>
                Undo anyway
              </Button>
            </>
          }
        >
          {ask.preview.operation ? (
            <Notice tone="danger">A {ask.preview.operation} is in progress. Finish or abort it first.</Notice>
          ) : (
            <p>
              {ask.preview.leaving.length - ask.preview.unpushed.length} of these commit(s) already exist on a remote branch. Undoing them rewrites history there would need a force push. Prefer “Revert” in Git History for
              shared commits.
            </p>
          )}
        </Modal>
      )}
    </div>
  );
}
