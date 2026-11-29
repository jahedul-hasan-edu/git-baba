import { useCallback, useEffect, useMemo, useRef, useState } from 'react';
import type { GhRepoContext, Workflow, WorkflowRun } from '../../../shared/github';
import { ErrorPanel } from '../../components/ErrorPanel';
import { duration, relTime, Skeleton, useGh, useMutation } from '../../components/github/common';
import { Face } from '../../components/github/Face';
import { Pill, PillItem } from '../../components/github/Pill';
import { ConfirmDialog } from '../../dialogs/ConfirmDialog';
import { call } from '../../services/api';
import { useApp } from '../../state/AppState';
import { DispatchDialog } from './actions/DispatchDialog';
import { RunDetail } from './actions/RunDetail';
import { elapsed, indexTags, openUrl, RunIcon, runState, STATE_LABEL, TagChip, tagsForRun, useTicker } from './actions/shared';
import { WorkflowStudio, type StudioTarget } from './actions/WorkflowStudio';
import { GitHubRepoShell } from './GitHubRepoShell';

export function ActionsTab() {
  return <GitHubRepoShell what="GitHub Actions">{(ctx, repoId) => <Actions key={repoId} repoId={repoId} ctx={ctx} />}</GitHubRepoShell>;
}

/** Kept for other views that show a plain status. */
export function RunStatus({ status, conclusion }: { status: string; conclusion: string | null }) {
  const s = runState(status, conclusion);
  return (
    <span className="row" style={{ gap: 6, display: 'inline-flex' }}>
      <RunIcon status={status} conclusion={conclusion} size={14} /> {STATE_LABEL[s]}
    </span>
  );
}

type StatusFilter = '' | 'in_progress' | 'queued' | 'success' | 'failure' | 'cancelled';
const LIVE_MS = 5000;

function Actions({ repoId, ctx }: { repoId: string; ctx: GhRepoContext }) {
  const { toast } = useApp();
  const workflows = useGh(() => call('gh:workflows', { repoId }), [repoId]);
  const tags = useGh(() => call('gh:repoTags', { repoId }), [repoId]);
  const meta = useGh(() => call('gh:prMetadata', { repoId }), [repoId]);
  const [wf, setWf] = useState<Workflow | null>(null);
  const [branch, setBranch] = useState('');
  const [status, setStatus] = useState<StatusFilter>('');
  const [search, setSearch] = useState('');
  const [tagFilter, setTagFilter] = useState('');
  const [page, setPage] = useState(1);
  const [openRun, setOpenRun] = useState<number | null>(null);
  const [dispatch, setDispatch] = useState<Workflow | null>(null);
  const [studio, setStudio] = useState<StudioTarget | 'gallery' | null>(null);
  const [bulk, setBulk] = useState<{ kind: 'cancel' | 'rerun' | 'rerun-all'; runs: WorkflowRun[] } | null>(null);
  const { busy, run } = useMutation();
  const searchRef = useRef<HTMLInputElement>(null);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement).tagName;
      if (e.key === '/' && tag !== 'INPUT' && tag !== 'TEXTAREA') {
        e.preventDefault();
        searchRef.current?.focus();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
  useEffect(() => setPage(1), [wf, branch, status]);

  const runs = useGh(() => call('gh:runs', { repoId, workflowId: wf?.id, branch: branch || undefined, status: status || undefined, page }), [repoId, wf?.id, branch, status, page]);
  const canWrite = ctx.permissions.canWrite;
  const branches = meta.data?.branches ?? [];
  const { bySha, names } = useMemo(() => indexTags(tags.data), [tags.data]);

  const list = runs.data?.runs ?? [];
  const q = search.trim().toLowerCase();
  const rows = useMemo(
    () =>
      list
        .map((r) => ({ r, tags: tagsForRun(r, bySha, names), state: runState(r.status, r.conclusion) }))
        .filter(({ r, tags: t }) => (!tagFilter || t.includes(tagFilter)) && (!q || `${r.title} ${r.name} ${r.branch ?? ''} ${r.actor ?? ''} ${r.event} #${r.runNumber} ${t.join(' ')}`.toLowerCase().includes(q))),
    [list, bySha, names, tagFilter, q],
  );
  const active = list.filter((r) => r.status !== 'completed');
  const failed = list.filter((r) => r.status === 'completed' && (r.conclusion === 'failure' || r.conclusion === 'cancelled' || r.conclusion === 'timed_out'));
  const now = useTicker(active.length > 0);

  // Live list while anything runs.
  const reload = runs.reload;
  useEffect(() => {
    if (active.length === 0 || openRun || studio) return;
    const t = window.setInterval(() => void reload(), LIVE_MS);
    return () => window.clearInterval(t);
  }, [active.length, openRun, studio, reload]);

  const onChanged = useCallback(() => {
    void runs.reload();
    void workflows.reload();
  }, [runs, workflows]);

  if (studio) {
    return (
      <WorkflowStudio
        repoId={repoId}
        ctx={ctx}
        branches={branches}
        initial={studio === 'gallery' ? null : studio}
        onClose={() => setStudio(null)}
        onCommitted={() => {
          setStudio(null);
          setTimeout(() => void workflows.reload(), 2000);
        }}
      />
    );
  }
  if (openRun) return <RunDetail repoId={repoId} runId={openRun} canWrite={canWrite} tags={tags.data} onBack={() => setOpenRun(null)} onChanged={onChanged} />;

  const wfLast = (w: Workflow) => (w.lastRun ? runState(w.lastRun.status, w.lastRun.conclusion) : null);
  const running = list.filter((r) => runState(r.status, r.conclusion) === 'running').length;
  const waiting = list.filter((r) => runState(r.status, r.conclusion) === 'waiting').length;
  const TABS: { id: StatusFilter; label: string; tone: string; n: number }[] = [
    { id: '', label: 'All', tone: '', n: list.length },
    { id: 'in_progress', label: 'Running', tone: 'running', n: running },
    { id: 'queued', label: 'Waiting', tone: 'waiting', n: list.filter((r) => ['queued', 'waiting'].includes(runState(r.status, r.conclusion))).length },
    { id: 'failure', label: 'Failed', tone: 'failure', n: list.filter((r) => runState(r.status, r.conclusion) === 'failure').length },
    { id: 'success', label: 'Success', tone: 'success', n: list.filter((r) => runState(r.status, r.conclusion) === 'success').length },
  ];

  return (
    <div className="content prd2 acx">
      <header className="prd2-head">
        <div className="prd2-title">
          <h1>Actions</h1>
          <div className="prd2-sub">
            {ctx.name}
            {running > 0 && <> · {running} running</>}
            {waiting > 0 && <span className="acx-wait"> · {waiting} awaiting approval</span>}
          </div>
        </div>
        <span className="spacer" />
        {wf && (
          <>
            <button className="acx-ghost" disabled={!canWrite} onClick={() => setStudio({ path: wf.path, branch: ctx.defaultBranch })} title={`Edit ${wf.path}`}>
              ✎ Edit
            </button>
            <button className="acx-ghost" disabled={!canWrite} title={canWrite ? 'Run this workflow manually (workflow_dispatch)' : 'Requires write access'} onClick={() => setDispatch(wf)}>
              ▶ Run workflow
            </button>
          </>
        )}
        <div className="prd2-search">
          <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" aria-hidden>
            <circle cx="7" cy="7" r="4.5" />
            <path d="M10.5 10.5 14 14" />
          </svg>
          <input ref={searchRef} value={search} onChange={(e) => setSearch(e.target.value)} onKeyDown={(e) => e.key === 'Escape' && (search ? setSearch('') : e.currentTarget.blur())} placeholder="Search runs, tags, people" spellCheck={false} />
          <kbd title="Press / to search">/</kbd>
        </div>
        <button className="prd2-new" disabled={!canWrite} title={canWrite ? 'Create a workflow from a template, the Marketplace, or from scratch' : 'Requires write access'} onClick={() => setStudio('gallery')}>
          + Workflow
        </button>
      </header>

      <div className="prd2-bar">
        <Pill label="Workflow" value={wf ? wf.name : 'All'}>
          {(close) => (
            <>
              <PillItem on={!wf} onClick={() => (setWf(null), close())}>
                All workflows
              </PillItem>
              <div className="prd2-sep" />
              {(workflows.data ?? []).map((w) => (
                <PillItem key={w.id} on={wf?.id === w.id} tone={wfLast(w) ?? 'none'} onClick={() => (setWf(w), close())}>
                  {w.name}
                  {w.state !== 'active' ? ` (${w.state.replace(/_/g, ' ')})` : ''}
                </PillItem>
              ))}
            </>
          )}
        </Pill>
        <Pill label="Branch" value={branch || 'All'}>
          {(close) => (
            <>
              <PillItem on={!branch} onClick={() => (setBranch(''), close())}>
                All branches
              </PillItem>
              <div className="prd2-sep" />
              {(branches.length ? branches : [ctx.defaultBranch]).map((b) => (
                <PillItem key={b} on={branch === b} onClick={() => (setBranch(b), close())}>
                  {b}
                </PillItem>
              ))}
            </>
          )}
        </Pill>
        <Pill label="Tag" value={tagFilter || 'All'}>
          {(close) => (
            <>
              <PillItem on={!tagFilter} onClick={() => (setTagFilter(''), close())}>
                All tags
              </PillItem>
              <div className="prd2-sep" />
              {(tags.data ?? []).slice(0, 200).map((t) => (
                <PillItem key={t.name} on={tagFilter === t.name} onClick={() => (setTagFilter(t.name), close())}>
                  {t.name}
                </PillItem>
              ))}
            </>
          )}
        </Pill>
        {(wf || branch || tagFilter || status || search) && (
          <button
            className="prd2-reset"
            onClick={() => {
              setWf(null);
              setBranch('');
              setTagFilter('');
              setStatus('');
              setSearch('');
            }}
          >
            Reset
          </button>
        )}
        <span className="spacer" />
        <Pill label="Status" value={TABS.find((t) => t.id === status)?.label ?? 'All'} tone={TABS.find((t) => t.id === status)?.tone || undefined} alignRight>
          {(close) =>
            TABS.map((t) => (
              <PillItem key={t.id || 'all'} on={status === t.id} tone={t.tone || undefined} count={t.n} onClick={() => (setStatus(t.id), close())}>
                {t.label}
              </PillItem>
            ))
          }
        </Pill>
      </div>

      {runs.error && <ErrorPanel error={runs.error} />}
      {runs.loading && !runs.data && <Skeleton kind="runs" rows={6} label="Loading workflow runs" />}
      {runs.data && rows.length === 0 && <div className="empty">{list.length ? 'No run matches these filters.' : 'No workflow runs yet.'}</div>}

      <div className="acx-list">
        {rows.map(({ r, tags: rt, state }) => {
          const t = elapsed(r.startedAt ?? r.createdAt, r.status === 'completed' ? r.updatedAt : null, now);
          return (
            <div key={r.id} className={`acx-row s-${state}`} onClick={() => setOpenRun(r.id)}>
              <RunIcon status={r.status} conclusion={r.conclusion} size={18} />
              <div className="acx-main">
                <div className="acx-t">
                  <span className="acx-title">{r.title || r.name}</span>
                  {rt.slice(0, 2).map((tag) => (
                    <TagChip key={tag} name={tag} />
                  ))}
                  <span className="acx-num">#{r.runNumber}</span>
                  {r.attempt > 1 && <span className="acx-num">· attempt {r.attempt}</span>}
                </div>
                <div className="acx-meta">
                  {r.actor && <Face login={r.actor} size={18} />}
                  <span>
                    <strong>{r.actor ?? 'someone'}</strong> {r.event === 'schedule' ? 'scheduled' : 'started'} {relTime(r.createdAt)}
                  </span>
                  {r.branch && !rt.includes(r.branch) && (
                    <>
                      <span className="prd2-dot">·</span>
                      <span className="prd2-ref">{r.branch}</span>
                    </>
                  )}
                  <span className="prd2-dot">·</span>
                  <span>{wf ? r.event.replace(/_/g, ' ') : r.name}</span>
                  {state === 'waiting' && <span className="acx-wait">· awaiting approval</span>}
                </div>
              </div>
              <div className="acx-side">
                {state === 'running' ? (
                  <RunProgress repoId={repoId} runId={r.id} elapsedMs={t} />
                ) : state === 'waiting' ? (
                  <span className="acx-waiting">Waiting for approval</span>
                ) : state === 'queued' ? (
                  <span className="acx-dur">Queued</span>
                ) : (
                  <span className="acx-dur" title={`Finished ${relTime(r.updatedAt)}`}>
                    ⏱ {duration(t)}
                  </span>
                )}
              </div>
              <RunMenu
                run={r}
                canWrite={canWrite && !busy}
                onOpen={() => setOpenRun(r.id)}
                onRerun={() => setBulk({ kind: 'rerun-all', runs: [r] })}
                onRerunFailed={() => setBulk({ kind: 'rerun', runs: [r] })}
                onCancel={() => setBulk({ kind: 'cancel', runs: [r] })}
                onGitHub={() => openUrl(r.url)}
              />
            </div>
          );
        })}
      </div>

      {(active.length > 0 || failed.length > 0) && (
        <div className="acx-bulk">
          {active.length > 0 && (
            <button className="acx-ghost danger" disabled={!canWrite || busy} onClick={() => setBulk({ kind: 'cancel', runs: active })}>
              Cancel all running ({active.length})
            </button>
          )}
          {failed.length > 0 && (
            <button className="acx-ghost" disabled={!canWrite || busy} onClick={() => setBulk({ kind: 'rerun', runs: failed })}>
              Re-run all failed ({failed.length})
            </button>
          )}
        </div>
      )}
      {runs.data && (page > 1 || runs.data.hasMore) && (
        <div className="row">
          <button className="btn sm" disabled={page <= 1} onClick={() => setPage((p) => p - 1)}>
            ← Newer
          </button>
          <span className="small muted">Page {page}</span>
          <button className="btn sm" disabled={!runs.data.hasMore} onClick={() => setPage((p) => p + 1)}>
            Older →
          </button>
        </div>
      )}

      {dispatch && (
        <DispatchDialog
          repoId={repoId}
          ctx={ctx}
          workflow={dispatch}
          branches={branches}
          tags={tags.data}
          onClose={() => setDispatch(null)}
          onStarted={(id) => {
            void runs.reload();
            if (id) setOpenRun(id);
            else toast('Workflow started — it appears in the list in a moment');
          }}
        />
      )}
      {bulk && (
        <ConfirmDialog
          title={bulk.kind === 'cancel' ? (bulk.runs.length > 1 ? `Cancel ${bulk.runs.length} running runs` : 'Cancel run') : bulk.runs.length > 1 ? `Re-run ${bulk.runs.length} runs` : 'Re-run run'}
          explanation={
            <>
              {bulk.kind === 'cancel' ? 'Stops' : 'Starts again'}:{' '}
              {bulk.runs
                .slice(0, 5)
                .map((r) => `${r.name} #${r.runNumber}`)
                .join(', ')}
              {bulk.runs.length > 5 ? ` and ${bulk.runs.length - 5} more` : ''}.
            </>
          }
          impact={bulk.kind === 'cancel' ? 'Running jobs are stopped; partial results (and partial deployments) may remain.' : 'Failed jobs are re-run (all jobs for successful runs). Uses Actions minutes and may repeat deployment steps.'}
          confirmLabel={bulk.kind === 'cancel' ? 'Cancel' : 'Re-run'}
          danger={bulk.kind === 'cancel'}
          onCancel={() => setBulk(null)}
          onConfirm={async () => {
            const items = bulk.runs;
            setBulk(null);
            let ok = 0;
            for (const r of items) {
              const action = bulk.kind === 'cancel' ? 'cancel' : bulk.kind === 'rerun-all' || r.conclusion === 'success' ? 'rerun' : 'rerun-failed';
              const done = await run(() => call('gh:runAction', { repoId, runId: r.id, action, confirmed: true }).then(() => true));
              if (done) ok++;
            }
            toast(`${bulk.kind === 'cancel' ? 'Cancellation requested for' : 'Re-run started for'} ${ok} of ${items.length} run(s)`);
            setTimeout(() => void runs.reload(), 1500);
          }}
        />
      )}
    </div>
  );
}

/** A running run's live progress: "Step 4 of 5 · Deploy · 3m 10s" over a thin bar (steps across all jobs). */
function RunProgress({ repoId, runId, elapsedMs }: { repoId: string; runId: number; elapsedMs: number | null }) {
  const [p, setP] = useState<{ done: number; total: number; current: string | null } | null>(null);
  useEffect(() => {
    let live = true;
    const load = () =>
      call('gh:runJobs', { repoId, runId })
        .then(({ jobs }) => {
          if (!live) return;
          const steps = jobs.flatMap((j) => j.steps);
          const done = steps.filter((s) => s.status === 'completed').length;
          const cur = steps.find((s) => s.status === 'in_progress') ?? null;
          setP({ done, total: steps.length, current: cur?.name ?? jobs.find((j) => j.status === 'in_progress')?.name ?? null });
        })
        .catch(() => undefined);
    void load();
    const t = window.setInterval(load, 5000);
    return () => {
      live = false;
      window.clearInterval(t);
    };
  }, [repoId, runId]);
  const pct = p && p.total ? Math.min(100, Math.round(((p.done + 0.5) / p.total) * 100)) : 30;
  return (
    <span className="acx-prog">
      <span className="acx-bar">
        <i style={{ width: `${pct}%` }} className={p ? '' : 'indet'} />
      </span>
      <span className="acx-prog-t">
        {p && p.total ? `Step ${Math.min(p.done + 1, p.total)} of ${p.total}` : 'Running'}
        {p?.current ? ` · ${p.current}` : ''} · {duration(elapsedMs)}
      </span>
    </span>
  );
}

/** ⋮ per run: Open, Re-run, Re-run failed jobs, Open on GitHub, Cancel run. */
function RunMenu({ run, canWrite, onOpen, onRerun, onRerunFailed, onCancel, onGitHub }: { run: WorkflowRun; canWrite: boolean; onOpen: () => void; onRerun: () => void; onRerunFailed: () => void; onCancel: () => void; onGitHub: () => void }) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const down = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && setOpen(false);
    const key = (e: KeyboardEvent) => e.key === 'Escape' && setOpen(false);
    window.addEventListener('mousedown', down);
    window.addEventListener('keydown', key);
    return () => {
      window.removeEventListener('mousedown', down);
      window.removeEventListener('keydown', key);
    };
  }, [open]);
  const done = run.status === 'completed';
  const failedRun = done && run.conclusion !== 'success';
  const item = (label: string, ico: string, fn: () => void, opts: { disabled?: boolean; danger?: boolean } = {}) => (
    <button
      className={`acx-mi ${opts.danger ? 'danger' : ''}`}
      disabled={opts.disabled}
      onClick={() => {
        setOpen(false);
        fn();
      }}
    >
      <span className="acx-mi-ico">{ico}</span>
      {label}
    </button>
  );
  return (
    <div className="acx-menu" ref={ref} onClick={(e) => e.stopPropagation()}>
      <button className={`acx-dots ${open ? 'on' : ''}`} onClick={() => setOpen((o) => !o)} aria-label="Run actions" aria-expanded={open}>
        <svg width="14" height="14" viewBox="0 0 16 16" fill="currentColor" aria-hidden>
          <circle cx="8" cy="3.2" r="1.4" />
          <circle cx="8" cy="8" r="1.4" />
          <circle cx="8" cy="12.8" r="1.4" />
        </svg>
      </button>
      {open && (
        <div className="acx-pop pop-in" role="menu">
          {item('Open', '↗', onOpen)}
          {item('Re-run', '↻', onRerun, { disabled: !canWrite || !done })}
          {item('Re-run failed jobs', '↻', onRerunFailed, { disabled: !canWrite || !failedRun })}
          {item('Open on GitHub', '⧉', onGitHub)}
          <div className="prd2-sep" />
          {item('Cancel run', '⊘', onCancel, { disabled: !canWrite || done, danger: true })}
        </div>
      )}
    </div>
  );
}
