import { useEffect, useMemo, useState } from 'react';
import type { PrDetails, PrFilesResult, ReviewThread } from '../../../shared/github';
import { ErrorPanel } from '../../components/ErrorPanel';
import { relTime, useGh, useMutation } from '../../components/github/common';
import { call } from '../../services/api';
import { FilesTree } from './pr/FilesTree';
import { Avatar } from '../../components/ui/Avatar';
import { Loading } from '../../components/ui/Loading';

interface Props {
  repoId: string;
  pr: PrDetails;
  onFilesLoaded: (f: PrFilesResult) => void;
}

/** The pull request's changed files, as a tree only (no diffs, no line comments). */
export function PrFiles({ repoId, pr, onFilesLoaded }: Props) {
  const files = useGh(async () => {
    const r = await call('gh:prFiles', { repoId, number: pr.number });
    onFilesLoaded(r);
    return r;
  }, [repoId, pr.number, pr.headRefOid]);
  const [collapsedDirs, setCollapsedDirs] = useState<Set<string>>(new Set());
  const [filter, setFilter] = useState('');
  const [active, setActive] = useState<string | null>(null);
  // Folders start collapsed: every folder of every changed file.
  const fileList = files.data?.files;
  useEffect(() => {
    if (!fileList) return;
    const dirs = new Set<string>();
    for (const f of fileList) {
      const parts = f.path.split('/');
      for (let i = 1; i < parts.length; i++) dirs.add(parts.slice(0, i).join('/'));
    }
    setCollapsedDirs(dirs);
  }, [fileList]);
  const threadCounts = useMemo(() => {
    const m = new Map<string, number>();
    for (const t of pr.reviewThreads) m.set(t.path, (m.get(t.path) ?? 0) + 1);
    return m;
  }, [pr.reviewThreads]);

  if (files.error) return <div className="content"><ErrorPanel error={files.error} /></div>;
  if (!files.data) return <div className="pdv-files"><Loading label="Loading files" /></div>;

  return (
    <div className="pdv-files">
      <FilesTree
        files={files.data.files}
        filter={filter}
        onFilter={setFilter}
        collapsed={collapsedDirs}
        setCollapsed={setCollapsedDirs}
        active={active}
        threadCounts={threadCounts}
        truncated={files.data.truncated}
        onPick={setActive}
      />
    </div>
  );
}

export function ThreadView({ repoId, pr, thread, onChanged }: { repoId: string; pr: PrDetails; thread: ReviewThread; onChanged: () => void }) {
  const [reply, setReply] = useState('');
  const [replying, setReplying] = useState(false);
  const [editing, setEditing] = useState<{ id: number; body: string } | null>(null);
  const [collapsed, setCollapsed] = useState(thread.isResolved);
  const { busy, run } = useMutation();
  const first = thread.comments[0];

  const sendReply = async () => {
    if (!reply.trim() || !first) return;
    const ok = await run(() => call('gh:prReply', { repoId, number: pr.number, commentId: first.databaseId, body: reply }), 'Reply posted');
    if (ok !== undefined) {
      setReply('');
      setReplying(false);
      onChanged();
    }
  };

  return (
    <div className={`thread ${thread.isResolved ? 'resolved' : ''}`}>
      <div className="row small">
        <span className="mono muted grow">
          {thread.path}
          {thread.line ? `:${thread.line}` : ''}
          {thread.isOutdated && <span className="badge warn" style={{ marginLeft: 6 }}>outdated</span>}
          {thread.isResolved && <span className="badge ok" style={{ marginLeft: 6 }}>resolved</span>}
        </span>
        {thread.isResolved && (
          <button className="btn sm ghost" onClick={() => setCollapsed((c) => !c)}>
            {collapsed ? 'Show' : 'Hide'}
          </button>
        )}
        {!thread.isResolved && thread.viewerCanResolve && (
          <button className="btn sm" disabled={busy} onClick={() => run(() => call('gh:prResolveThread', { repoId, threadId: thread.id, resolved: true }), 'Conversation resolved').then(onChanged)}>
            Resolve conversation
          </button>
        )}
        {thread.isResolved && thread.viewerCanUnresolve && (
          <button className="btn sm" disabled={busy} onClick={() => run(() => call('gh:prResolveThread', { repoId, threadId: thread.id, resolved: false }), 'Conversation unresolved').then(onChanged)}>
            Unresolve
          </button>
        )}
      </div>
      {!collapsed && (
        <>
          {thread.comments.map((c) => (
            <div key={c.id} className="thread-comment">
              <div className="row small">
                <Avatar name={c.author?.login} />
                <strong>{c.author?.login ?? 'ghost'}</strong>
                <span className="muted">{relTime(c.createdAt)}</span>
                <span className="spacer" />
                {c.viewerCanUpdate && editing?.id !== c.databaseId && (
                  <button className="btn sm ghost" onClick={() => setEditing({ id: c.databaseId, body: c.body })}>
                    Edit
                  </button>
                )}
              </div>
              {editing?.id === c.databaseId ? (
                <div className="inline-composer">
                  <textarea rows={3} value={editing.body} onChange={(e) => setEditing({ id: c.databaseId, body: e.target.value })} />
                  <div className="row">
                    <span className="spacer" />
                    <button className="btn sm cancel" onClick={() => setEditing(null)}>
                      Cancel
                    </button>
                    <button
                      className="btn sm primary"
                      disabled={busy || !editing.body.trim()}
                      onClick={() =>
                        run(() => call('gh:prEditComment', { repoId, kind: 'review', databaseId: c.databaseId, body: editing.body }), 'Comment updated').then((r) => {
                          if (r !== undefined) {
                            setEditing(null);
                            onChanged();
                          }
                        })
                      }
                    >
                      Update comment
                    </button>
                  </div>
                </div>
              ) : (
                <div className="md-text">{c.body}</div>
              )}
            </div>
          ))}
          {replying ? (
            <div className="inline-composer">
              <textarea autoFocus rows={2} value={reply} onChange={(e) => setReply(e.target.value)} placeholder="Reply…" />
              <div className="row">
                <span className="spacer" />
                <button className="btn sm cancel" onClick={() => setReplying(false)}>
                  Cancel
                </button>
                <button className="btn sm primary" disabled={busy || !reply.trim()} onClick={sendReply}>
                  Reply
                </button>
              </div>
            </div>
          ) : (
            <button className="btn sm ghost" onClick={() => setReplying(true)}>
              Reply…
            </button>
          )}
        </>
      )}
    </div>
  );
}
