import { Fragment, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { layoutGraph } from '../../shared/graphLayout';
import type { CommitDetails, FriendlyError, GraphCommit, HistoryQuery, HistoryScope, RepoStatus } from '../../shared/types';
import { ChangesPage } from './ChangesPage';
import { CleanSlate } from './changes/CleanSlate';
import { relative } from '../components/FileDiffList';
import { ErrorPanel } from '../components/ErrorPanel';
import { CompareStudio } from './history/CompareStudio';
import { announceFilter, CLEAR_EVENT, JUMP_EVENT, takeJump } from '../services/jump';
import { call, toFriendly } from '../services/api';
import { useApp } from '../state/AppState';

import { useCommitActions, type CommitAction } from './history/CommitActions';
import { CommitDetailHeader } from './history/CommitDetailHeader';
import { CommitFilesExplorer } from './history/CommitFilesExplorer';
import { CommitMenu } from './history/CommitMenu';
import { Avatar } from '../components/ui/Avatar';
import { CLOSE_DOCK_EVENT } from '../services/dock';
import { HistoryQueryBar } from './history/HistoryQueryBar';
import { BranchExplorer } from './history/BranchExplorer';
import { RefActionsContext, RefChip, type RefActions } from './history/RefChip';
import { branchColor, LANE_COLORS } from './history/graphStyle';
import { Modal } from '../components/ui/Modal';
import { SwitchBranchDialog } from '../dialogs/BranchDialogs';
import { onCompareRequest } from '../services/compareRequest';
import { useNavMode } from '../services/navMode';
import { prefGet, prefSet } from '../services/repoPrefs';
import { dialogOpen, layerOpen } from '../components/ui/useTopLayer';
import { peekOpenFile } from '../services/openFile';
import { Segmented } from '../components/ui/Segmented';
import { EmptyState } from '../components/ui/EmptyState';
import { Icon } from '../components/ui/Icon';
import { Loading } from '../components/ui/Loading';

const ROW_H = 58;
/** One-line commit rows. */
const CROW_H = 38;
const LANE_W = 20;
const laneX = (i: number) => i * LANE_W + LANE_W / 2;
const color = (i: number) => LANE_COLORS[i % LANE_COLORS.length];

function BranchChip({ name }: { name: string; title?: string }) {
  const remote = /^[^/]+\/./.test(name) && name.startsWith('origin/');
  return <RefChip name={name} kind={remote ? 'remote' : 'made-on'} color={branchColor(name)} title={`Made on ${name} — click for actions`} />;
}

function MergedMark({ main }: { main: string }) {
  return (
    <span className="merged-mark" title={`Already merged into ${main}`}>
      <Icon name="ok" size={14} /> in {main.replace(/^origin\//, '')}
    </span>
  );
}

/** One row of the commit graph: lane lines in, an author-avatar node, and edges out to the parents. */

/** Tags created on a commit, as interactive chips (the first `max`; the rest behind a "+N" toggle). */
function TagChips({ refs, max = 2 }: { refs: string[]; max?: number }) {
  const [all, setAll] = useState(false);
  const tags = refs.filter((r) => r.startsWith('tag: ')).map((r) => r.slice(5));
  if (tags.length === 0) return null;
  const shown = all ? tags : tags.slice(0, max);
  return (
    <>
      {shown.map((t) => (
        <RefChip key={t} name={t} kind="tag" color="var(--warn)" />
      ))}
      {tags.length > max && (
        <span
          className="rchip more"
          title={all ? 'Show fewer' : tags.slice(max).join('\n')}
          onClick={(e) => {
            e.stopPropagation();
            setAll((a) => !a);
          }}
        >
          {all ? '−' : `+${tags.length - max}`}
        </span>
      )}
    </>
  );
}

/** The release a commit first shipped in (nearest tag containing it). Hidden when the tag sits on the commit itself. */
function ReleaseChip({ info, full }: { info: GraphCommit['releasedIn']; full?: boolean }) {
  const actions = useContext(RefActionsContext);
  if (!info || (info.exact && !full)) return null;
  return (
    <span
      className="release-chip copyable"
      title={`${info.exact ? `Tagged ${info.tag}` : `First released in ${info.tag}`} — click to copy`}
      onClick={(e) => {
        e.stopPropagation();
        actions?.copy(info.tag, 'Tag');
      }}
    >
      <Icon name="box" size={14} /> {info.exact ? info.tag : `in ${info.tag}`}
    </span>
  );
}

/** Branch refs as interactive chips: "main" + "origin/main" become one chip with a cloud, HEAD is filled. */
function RefPills({ refs, laneColor, remotes, max = 2, hide }: { refs: string[]; laneColor: string; remotes: Set<string>; max?: number; /** A branch already named by the run header above. */ hide?: string | null }) {
  const [all, setAll] = useState(false);
  const groups = new Map<string, { local: boolean; remotes: string[]; head: boolean }>();
  for (const r of refs) {
    if (r.startsWith('tag: ') || r === 'HEAD' || r.endsWith('/HEAD')) continue;
    const head = r.startsWith('HEAD -> ');
    const name = r.replace(/^HEAD -> /, '');
    const slash = name.indexOf('/');
    const isRemote = !head && slash > 0 && remotes.has(name.slice(0, slash));
    const key = isRemote ? name.slice(slash + 1) : name;
    const g = groups.get(key) ?? { local: false, remotes: [], head: false };
    if (isRemote) g.remotes.push(name.slice(0, slash));
    else g.local = true;
    g.head ||= head;
    groups.set(key, g);
  }
  if (hide) groups.delete(hide);
  const list = [...groups.entries()].sort((a, b) => Number(b[1].head) - Number(a[1].head));
  if (!list.length) return null;
  const shown = all ? list : list.slice(0, max);
  return (
    <>
      {shown.map(([name, g]) =>
        g.local ? (
          <RefChip key={name} name={name} kind="local" head={g.head} remotes={g.remotes} color={laneColor} />
        ) : (
          <RefChip key={name} name={`${g.remotes[0]}/${name}`} kind="remote" color={laneColor} />
        ),
      )}
      {list.length > max && (
        <span
          className="rchip more"
          title={all ? 'Show fewer' : list.slice(max).map(([n]) => n).join('\n')}
          onClick={(e) => {
            e.stopPropagation();
            setAll((a) => !a);
          }}
        >
          {all ? '−' : `+${list.length - max}`}
        </span>
      )}
    </>
  );
}

/** Where to jump in the graph (a branch or tag picked in the workspace rail). */
export interface GraphFocus {
  oid: string;
  ref: string;
  /** Bumped on every request, so picking the same ref twice still jumps. */
  n: number;
}

interface Props {
  /**
   * Inside the Changes workspace: the right pane also hosts the working changes ("WIP"), whose
   * file diff opens over the graph, and the head / dirty state comes from the live status.
   */
  workspace?: {
    status: RepoStatus | null;
    reload: () => Promise<void>;
    error: FriendlyError | null;
    focus: GraphFocus | null;
    /** Brings the hidden sidebar back (shown at the start of the toolbar). */
    railToggle?: ReactNode;
  };
}

/**
 * The history last shown for each repository and query. Switching repositories remounts this page; with the cache it
 * paints the previous list (and selection) at once, then re-reads only if HEAD or a branch or tag moved since —
 * which is what a commit, push, pull, merge or any other write does.
 */
interface HistCache {
  commits: GraphCommit[];
  hasMore: boolean;
  mainRef: string | null;
  tips: string | null;
  selected: string | null;
}
const histCache = new Map<string, HistCache>();
/** The query key last shown per repository (for the first paint, before the query is known). */
const lastKeyOf = new Map<string, string>();
const HIST_CACHE_MAX = 24;
function putHist(key: string, repoId: string, entry: HistCache) {
  histCache.delete(key);
  histCache.set(key, entry);
  lastKeyOf.set(repoId, key);
  while (histCache.size > HIST_CACHE_MAX) histCache.delete(histCache.keys().next().value as string);
}
const lastHist = (repoId: string) => {
  const k = lastKeyOf.get(repoId);
  return k ? histCache.get(k) : undefined;
};

export function GitHistoryPage({ workspace }: Props = {}) {
  const { activeRepo, revision, bump, toast, showError } = useApp();
  const repoId = activeRepo!.id;
  const ws = workspace ?? null;
  const [refs, setRefs] = useState<{ current: string | null; branches: string[]; remotes: string[]; tags: string[] } | null>(null);
  const [authors, setAuthors] = useState<{ name: string; email: string; commits: number }[]>([]);
  // The workspace shows every branch by default (like a repository map) and remembers the choice.
  const [scope, setScopeRaw] = useState<string>(() => {
    if (!ws) return 'current';
    try {
      const s = prefGet('gb.ws.scope');
      return s === 'current' || s === 'all' || s === 'remotes' || s === 'tags' ? s : 'all';
    } catch {
      return 'all';
    }
  });
  const setScope = (s: string) => {
    setScopeRaw(s);
    if (ws && !s.startsWith('ref:'))
      try {
        prefSet('gb.ws.scope', s);
      } catch {
        /* per-viewer convenience */
      }
  };
  // Workspace: the right pane shows the working changes until a commit is opened. Coming back to the page, the commit
  // picked before is still picked and shown, unless a changed file is to be opened.
  const [wip, setWip] = useState(() => !!ws && (!!peekOpenFile() || !lastHist(repoId)?.selected));
  const wipNow = useRef(wip);
  wipNow.current = wip;
  const [diffHost, setDiffHost] = useState<HTMLDivElement | null>(null);
  // A file diff open over the graph: neither graph view is "on", and picking one closes the diff.
  const [diffOpen, setDiffOpen] = useState(false);
  useEffect(() => {
    if (!diffHost) return;
    const sync = () => setDiffOpen(diffHost.childElementCount > 0);
    sync();
    const mo = new MutationObserver(sync);
    mo.observe(diffHost, { childList: true });
    return () => mo.disconnect();
  }, [diffHost]);
  const pendingFocus = useRef<GraphFocus | null>(null);
  const [author, setAuthor] = useState('');
  const [sinceDays, setSinceDays] = useState<number | null>(null);
  const [searchInput, setSearchInput] = useState('');
  const [search, setSearch] = useState('');
  // Branch Explorer lanes the query bar hides or isolates, and what the Explorer reports back.
  const [bxHidden, setBxHidden] = useState<Set<string>>(() => {
    try {
      return new Set(JSON.parse(prefGet('gb.bx.hidden') ?? '[]') as string[]);
    } catch {
      return new Set();
    }
  });
  const [bxSolo, setBxSolo] = useState<string | null>(null);
  const [bxInfo, setBxInfo] = useState<{ lanes: string[]; matches: number }>({ lanes: [], matches: 0 });
  const [findStep, setFindStep] = useState({ n: 0, back: false });
  const setLanes = (h: Set<string>, solo: string | null) => {
    setBxHidden(h);
    setBxSolo(solo);
    try {
      prefSet('gb.bx.hidden', JSON.stringify([...h]));
    } catch {
      /* per-viewer convenience */
    }
  };
  const [commits, setCommits] = useState<GraphCommit[]>(() => lastHist(repoId)?.commits ?? []);
  /** Branch runs folded away in the commit list, by the hash of the run's first commit. */
  const [foldedRuns, setFoldedRuns] = useState<Set<string>>(new Set());
  /** For every commit: the run of consecutive commits made on the same branch that it belongs to. */
  const runs = useMemo(() => {
    const out: { key: string; start: number; len: number; allMerged: boolean }[] = [];
    for (let i = 0; i < commits.length; ) {
      const key = commits[i].branch ?? '';
      let j = i;
      while (j < commits.length && (commits[j].branch ?? '') === key) j++;
      const r = { key, start: i, len: j - i, allMerged: commits.slice(i, j).every((x) => x.merged) };
      for (let k = i; k < j; k++) out.push(r);
      i = j;
    }
    return out;
  }, [commits]);
  const toggleRun = (h: string) =>
    setFoldedRuns((s) => {
      const n = new Set(s);
      if (n.has(h)) n.delete(h);
      else n.add(h);
      return n;
    });
  const [hasMore, setHasMore] = useState(() => lastHist(repoId)?.hasMore ?? false);
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<FriendlyError | null>(null);
  const [selected, setSelected] = useState<string | null>(() => (wip ? null : (lastHist(repoId)?.selected ?? null)));
  const [details, setDetails] = useState<CommitDetails | null>(null);
  const [showInfo, setShowInfo] = useState(false);
  const [studio, setStudio] = useState(false);
  /** Which graph draws the history: the lane list, or the Branch Explorer (time left → right, a row per branch). */
  const [graphView, setGraphViewRaw] = useState<'lanes' | 'explorer'>(() => {
    try {
      // Explorer is the default; "lanes" only when the user picked it.
      return prefGet('gb.graph.view2') === 'lanes' ? 'lanes' : 'explorer';
    } catch {
      return 'explorer';
    }
  });
  const setGraphView = (v: 'lanes' | 'explorer') => {
    setGraphViewRaw(v);
    try {
      prefSet('gb.graph.view2', v);
    } catch {
      /* per-viewer convenience */
    }
  };
  // The tab bar's Compare button opens the Compare window here.
  const openStudio = useRef<() => void>(() => undefined);
  const [mainRef, setMainRef] = useState<string | null>(() => lastHist(repoId)?.mainRef ?? null);
  /** Which query the shown list belongs to: the cache is only written under the key its list was read for. */
  const [shownKey, setShownKey] = useState<string | null>(() => lastKeyOf.get(repoId) ?? null);
  const [menu, setMenu] = useState<{ x: number; y: number; commit: GraphCommit } | null>(null);
  const listRef = useRef<HTMLDivElement>(null);
  // In the Changes workspace the right panel (working changes / commit details) is pinned: always a sidebar, never hidden.
  const pinned = !!ws;
  const [placement, setPlacement] = useState<'sidebar' | 'modal'>(() => {
    if (pinned) return 'sidebar';
    try {
      return prefGet('gb.history.placement') === 'modal' ? 'modal' : 'sidebar';
    } catch {
      return 'sidebar';
    }
  });
  const [paneW, setPaneW] = useState<number>(() => {
    try {
      // The workspace keeps the graph wider by default: the rail already takes room on the left.
      const saved = Number(prefGet(ws ? 'gb.ws.paneW' : 'gb.history.paneW')) || (ws ? 36 : 54);
      // A width saved before the Changes panel's narrower range still lands inside it.
      return ws ? Math.max(30, Math.min(42, saved)) : saved;
    } catch {
      return 54;
    }
  });
  const [modalOpen, setModalOpen] = useState(false);
  /** The right-hand sidebar starts hidden (pinned open in the workspace); selecting working changes or a commit opens it. */
  const [sideOpen, setSideOpen] = useState(pinned);
  const [switching, setSwitching] = useState<{ target: string; kind: 'local' | 'remote' } | null>(null);
  const splitRef = useRef<HTMLDivElement>(null);
  const [head, setHead] = useState<{ oid: string | null; dirty: number; branch: string | null; detached: boolean }>({ oid: null, dirty: 0, branch: null, detached: false });
  const [hoverBranch, setHoverBranch] = useState<string | null>(null);
  const [remoteNames, setRemoteNames] = useState<Set<string>>(new Set(['origin']));
  const { setRepoTab } = useApp();

  useEffect(() => {
    try {
      prefSet(ws ? 'gb.ws.paneW' : 'gb.history.paneW', String(Math.round(paneW)));
    } catch {
      /* per-viewer convenience */
    }
  }, [paneW]);

  useEffect(() => {
    const take = () => {
      const j = takeJump('commit', repoId);
      if (!j) return;
      setSearchInput(j.hash);
      setSearch(j.hash);
      setWip(false);
      setSelected(j.hash);
      if (placement === 'modal') setModalOpen(true);
    };
    take();
    window.addEventListener(JUMP_EVENT, take);
    return () => window.removeEventListener(JUMP_EVENT, take);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [repoId]);

  // The tab bar shows "Clear search" while a filter is on.
  useEffect(() => {
    announceFilter(!!search);
  }, [search]);
  useEffect(() => {
    const clear = () => {
      setSearchInput('');
      setSearch('');
    };
    window.addEventListener(CLEAR_EVENT, clear);
    return () => {
      window.removeEventListener(CLEAR_EVENT, clear);
      announceFilter(false);
    };
  }, []);

  useEffect(() => {
    // The Explorer highlights matches in place; the list view filters by the text. Prefixed text is a query being typed.
    const plain = /^\s*(on:|in:|@|#|-|\+|since:)/i.test(searchInput) || graphView === 'explorer' ? '' : searchInput.trim();
    const t = setTimeout(() => setSearch(plain), 350);
    return () => clearTimeout(t);
  }, [searchInput, graphView]);

  useEffect(() => {
    // Kept as they are when nothing changed, so a refresh does not re-render the list for nothing.
    const same = <T,>(next: T) => (cur: T | null): T => (cur !== null && JSON.stringify(cur) === JSON.stringify(next) ? cur : next);
    call('graph:refs', { repoId })
      .then((r) => {
        setRefs(same(r));
        const names = [...new Set(r.remotes.map((x) => x.split('/')[0]))].sort();
        setRemoteNames((cur) => (names.length === cur.size && names.every((n) => cur.has(n)) ? cur : new Set(names)));
      })
      .catch(() => undefined);
    call('graph:authors', { repoId }).then((a) => setAuthors(same(a))).catch(() => undefined);
    if (ws) return;
    call('git:status', { repoId })
      .then((st) => setHead({ oid: st.headOid, dirty: st.staged.length + st.unstaged.length + st.untracked.length + st.conflicted.length, branch: st.branch, detached: st.detached }))
      .catch(() => undefined);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [repoId, revision]);

  // Workspace: head and the working-changes count follow the live status (refreshed in the background).
  const wsStatus = ws?.status ?? null;
  useEffect(() => {
    if (!wsStatus) return;
    const st = wsStatus;
    setHead({ oid: st.headOid, dirty: st.staged.length + st.unstaged.length + st.untracked.length + st.conflicted.length, branch: st.branch, detached: st.detached });
  }, [wsStatus]);
  // A new commit moves HEAD: reload the graph so it shows up straight away.
  const lastHead = useRef<string | null>(null);
  useEffect(() => {
    if (!ws || !head.oid) return;
    if (lastHead.current && lastHead.current !== head.oid) bump();
    lastHead.current = head.oid;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [head.oid]);

  // Worktree → History shows only the worktrees' branches; Branch → History only the branches without one.
  const navMode = useNavMode();
  const query = useMemo<HistoryQuery>(() => {
    const [kind, ref] = scope.includes(':') ? scope.split(/:(.+)/) : [scope];
    const worktrees = navMode === 'worktree' ? 'only' : 'exclude';
    return { scope: (ref ? 'ref' : kind) as HistoryScope, ref, author: author || undefined, sinceDays: sinceDays ?? undefined, search: search || undefined, limit: 300, worktrees };
  }, [scope, author, sinceDays, search, navMode]);

  const cacheKey = `${repoId}|${JSON.stringify(query)}`;
  /** Bumped by every new query: answers to an older one are dropped instead of overwriting the list. */
  const loadSeq = useRef(0);
  /** HEAD and ref positions the shown list was read at: a refresh with the same tips has nothing new. */
  const shownTips = useRef<string | null>(null);
  const shownCount = useRef(0);
  shownCount.current = commits.length;
  /** A first read or "load more" is running: a background refresh waits for the next turn. */
  const reading = useRef(false);
  const refreshing = useRef(false);
  const load = useCallback(
    async (append: boolean) => {
      const seq = append ? loadSeq.current : ++loadSeq.current;
      reading.current = true;
      setLoading(true);
      setError(null);
      // Read before the log, so a ref that moves meanwhile is seen as a change by the next refresh.
      const tips = append ? null : call('graph:tips', { repoId }).catch(() => null);
      try {
        // Fast path: the commits alone (a small first page so the graph appears at once), labels afterwards.
        const r = await call('graph:log', { repoId, query: { ...query, limit: append ? 400 : 120, skip: append ? shownCount.current : 0, decorate: false } });
        if (seq !== loadSeq.current) return;
        // The list is shown once, with its branch runs and labels: never a bare list that reshapes a moment later.
        const labels = r.commits.length ? await call('graph:decorate', { repoId, hashes: r.commits.map((c) => c.hash) }).catch(() => ({}) as Record<string, never>) : {};
        if (seq !== loadSeq.current) return;
        const page = r.commits.map((c) => (labels[c.hash] ? { ...c, ...labels[c.hash] } : c));
        // The tips go with the list they were read for (already settled: they were asked for before the log).
        const t = tips ? await tips : undefined;
        if (seq !== loadSeq.current) return;
        if (t !== undefined) shownTips.current = t;
        setCommits((c) => (append ? [...c, ...page] : page));
        if (!append) setShownKey(cacheKey);
        setHasMore(r.hasMore);
        setMainRef(r.mainRef);
      } catch (err) {
        if (seq === loadSeq.current) setError(toFriendly(err));
      } finally {
        if (seq === loadSeq.current) {
          reading.current = false;
          setLoading(false);
        }
      }
    },
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [repoId, query],
  );

  /**
   * A refresh (window focus, push, merge, a merged pull request, a new commit): the list stays exactly as it is
   * unless HEAD or a branch or tag moved. Then the new list is read in full, labels included, and swapped in at once:
   * no placeholder, no labels dropping out, and nothing re-renders when the commits come back the same.
   */
  const refreshAgain = useRef(false);
  const refresh = useCallback(async (): Promise<void> => {
    if (reading.current) return;
    if (refreshing.current) {
      refreshAgain.current = true;
      return;
    }
    const seq = loadSeq.current;
    refreshing.current = true;
    try {
      const tips = await call('graph:tips', { repoId });
      if (reading.current || seq !== loadSeq.current || tips === shownTips.current) return;
      const r = await call('graph:log', { repoId, query: { ...query, limit: Math.min(2000, Math.max(120, shownCount.current)), skip: 0, decorate: false } });
      const labels = r.commits.length ? await call('graph:decorate', { repoId, hashes: r.commits.map((c) => c.hash) }) : {};
      if (reading.current || seq !== loadSeq.current) return;
      const next = r.commits.map((c) => (labels[c.hash] ? { ...c, ...labels[c.hash] } : c));
      shownTips.current = tips;
      const e = histCache.get(cacheKey);
      if (e) e.tips = tips;
      setCommits((cur) => (JSON.stringify(cur) === JSON.stringify(next) ? cur : next));
      setHasMore(r.hasMore);
      setMainRef(r.mainRef);
      setError(null);
    } catch {
      /* transient (repository mid-operation): the list stays as it is; the next refresh tries again */
    } finally {
      refreshing.current = false;
    }
    if (refreshAgain.current) {
      refreshAgain.current = false;
      return refresh();
    }
  }, [repoId, query]);

  // A new query (repository, scope, filters) reads the history afresh, with its placeholder — unless this repository
  // already showed it: then the cached list is put back and only re-read when a ref moved (refresh is tip-gated).
  useEffect(() => {
    const c = histCache.get(cacheKey);
    if (c && c.tips) {
      ++loadSeq.current;
      reading.current = false;
      setCommits(c.commits);
      setShownKey(cacheKey);
      setSelected((s) => (s && c.commits.some((x) => x.hash === s) ? s : wipNow.current ? null : c.selected));
      setHasMore(c.hasMore);
      setMainRef(c.mainRef);
      setError(null);
      setLoading(false);
      shownTips.current = c.tips;
      void refresh();
      return;
    }
    void load(false);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [load]);
  // Keep the cache in step with what is shown (list, labels, selection).
  useEffect(() => {
    if (loading || error || shownKey !== cacheKey) return;
    putHist(cacheKey, repoId, { commits, hasMore, mainRef, tips: shownTips.current, selected });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [commits, hasMore, mainRef, selected, loading, error, shownKey]);
  // Everything else that bumps the revision only refreshes it quietly.
  const seenRevision = useRef(revision);
  useEffect(() => {
    if (seenRevision.current === revision) return;
    seenRevision.current = revision;
    void refresh();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [revision]);

  useEffect(() => {
    if (!selected) return setDetails(null);
    let cancelled = false;
    call('graph:commit', { repoId, hash: selected })
      .then((d) => !cancelled && setDetails(d))
      .catch((err) => !cancelled && showError(err));
    return () => {
      cancelled = true;
    };
  }, [selected, repoId, showError]);

  const actions = useCommitActions({ repoId, current: head.detached ? null : head.branch, branches: refs?.branches ?? [], tags: refs?.tags ?? [], onChanged: bump });
  const runAction = (a: CommitAction, c: GraphCommit, opts?: { mode?: string }) => void actions.run(a, c, opts);

  const { rows, maxLanes } = useMemo(() => layoutGraph(commits), [commits]);
  const graphWidth = Math.min(maxLanes, 12) * LANE_W + 6;
  const index = selected ? commits.findIndex((c) => c.hash === selected) : -1;

  const navigate = useCallback(
    (delta: number) => {
      const next = commits[Math.max(0, Math.min(commits.length - 1, (index === -1 ? -1 : index) + delta))];
      if (!next) return;
      setWip(false);
      setSelected(next.hash);
      const el = listRef.current?.querySelector(`[data-hash="${next.hash}"]`);
      el?.scrollIntoView({ block: 'nearest' });
    },
    [commits, index],
  );

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if ((e.target as HTMLElement).tagName === 'INPUT' || (e.target as HTMLElement).tagName === 'TEXTAREA' || (e.target as HTMLElement).tagName === 'SELECT') return;
      // Keys already handled by the working-changes board, the diff or the rail stay there.
      if (e.defaultPrevented || (e.target as HTMLElement).closest?.('.cb-left, .ws-diff-host, .ws-rail')) return;
      // The list under a dialog stands still, except when the dialog shows the picked commit itself.
      if (dialogOpen() && placement !== 'modal') return;
      if (e.key === 'ArrowDown' || e.key === 'j') {
        e.preventDefault();
        navigate(1);
      }
      if (e.key === 'ArrowUp' || e.key === 'k') {
        e.preventDefault();
        navigate(-1);
      }
      if (layerOpen()) return;
      if (ws && e.key === 'w' && !e.ctrlKey && !e.metaKey && !e.altKey) {
        e.preventDefault();
        return openWip();
      }
      if (ws && e.key === 'Escape' && !wip && selected && !document.querySelector('.ws-diff, .fx-dock')) {
        e.preventDefault();
        return openWip();
      }
      const c = index >= 0 ? commits[index] : null;
      if (!c || e.ctrlKey || e.metaKey || e.altKey) return;
      const keys: Record<string, CommitAction> = { c: 'copy-sha', b: 'branch', t: 'tag', p: 'cherry-pick' };
      if (keys[e.key]) {
        e.preventDefault();
        runAction(keys[e.key], c);
      } else if (e.key === 'ContextMenu' || (e.shiftKey && e.key === 'F10')) {
        e.preventDefault();
        const r = listRef.current?.querySelector(`[data-hash="${c.hash}"]`)?.getBoundingClientRect();
        if (r) setMenu({ x: r.left + 120, y: r.top + r.height / 2, commit: c });
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [navigate, index, commits, placement]);

  // A branch or tag picked in the rail: open its tip commit, showing that ref if it is not loaded.
  const openFocus = useCallback(
    (f: GraphFocus) => {
      if (!commits.some((c) => c.hash === f.oid)) return false;
      setWip(false);
      setSelected(f.oid);
      if (placement === 'modal') setModalOpen(true);
      requestAnimationFrame(() => {
        const el = listRef.current?.querySelector<HTMLElement>(`[data-hash="${f.oid}"]`);
        el?.scrollIntoView({ block: 'center', behavior: 'smooth' });
        el?.classList.remove('ws-ping');
        void el?.offsetWidth;
        el?.classList.add('ws-ping');
      });
      return true;
    },
    [commits, placement],
  );
  const focus = ws?.focus ?? null;
  useEffect(() => {
    if (!focus) return;
    if (!openFocus(focus)) {
      pendingFocus.current = focus;
      setScopeRaw(`ref:${focus.ref}`);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [focus?.n]);
  useEffect(() => {
    const f = pendingFocus.current;
    if (f && !loading && openFocus(f)) pendingFocus.current = null;
  }, [commits, loading, openFocus]);

  // Pop-up placement: the working-changes window is only for changes. Once everything is committed it closes on its
  // own, and with nothing to commit it does not open (a short note says so instead).
  const wsClean = !!ws?.status && ws.status.staged.length + ws.status.unstaged.length + ws.status.untracked.length + ws.status.conflicted.length === 0;
  useEffect(() => {
    if (placement === 'modal' && modalOpen && wip && wsClean) setModalOpen(false);
  }, [placement, modalOpen, wip, wsClean]);

  const openWip = () => {
    if (placement === 'modal' && wsClean && !(wip && modalOpen)) {
      setWip(true);
      setSelected(null);
      toast(`Nothing to commit on ${ws?.status?.branch ?? 'this branch'}`, 'info');
      return;
    }
    // Clicking the active working-changes pill again hides the panel (except when it is pinned).
    if (!pinned && wip && (placement === 'sidebar' ? sideOpen : modalOpen)) {
      setSideOpen(false);
      setModalOpen(false);
      return;
    }
    setWip(true);
    setSideOpen(placement === 'sidebar');
    setSelected(null);
    // Pop-up placement: the working changes open in their own window (tree + commit on the left, diff on the right).
    setModalOpen(placement === 'modal');
  };

  const clickCommit = (hash: string) => {
    setWip(false);
    setSelected(hash);
    setSideOpen(placement === 'sidebar');
    if (placement === 'modal') setModalOpen(true);
  };

  const copy = async (text: string, what: string) => {
    try {
      await call('app:copyText', { text });
      toast(`${what} copied`);
    } catch (err) {
      showError(err);
    }
  };

  openStudio.current = () => setStudio(true);
  useEffect(() => onCompareRequest(() => openStudio.current()), []);
  const mainShort = mainRef?.replace(/^origin\//, '') ?? null;
  const onMain = (c: GraphCommit) => !!c.branch && (c.branch === mainRef || c.branch === mainShort);
  /** Tags on loaded commits: a row then never repeats one as "in <tag>" — the tagged commit already shows it. */
  const listTags = useMemo(() => new Set(commits.flatMap((c) => c.refs.filter((r) => r.startsWith('tag: ')).map((r) => r.slice(5)))), [commits]);
  const selectedCommit = selected ? commits.find((c) => c.hash === selected) ?? null : null;

  const refActions: RefActions = {
    filter: (r) => setScope(`ref:${r}`),
    switchTo: (name, kind) => {
      if (kind === 'local' && !head.detached && head.branch === name) return toast(`Already on ${name}`, 'info');
      setSwitching({ target: name, kind });
    },
    copy: (text, what) => void copy(text, what),
    current: head.detached ? null : head.branch,
  };

  const wipPane = ws && wip && (
    <ChangesPage
      status={ws.status}
      reload={ws.reload}
      error={ws.error}
      docked={{
        diffHost,
        clean: ws.status ? (
          <CleanSlate
            repoId={repoId}
            status={ws.status}
            compact
            onOpenCommit={(hash) => {
              if (commits.some((c) => c.hash === hash)) clickCommit(hash);
            }}
          />
        ) : null,
      }}
    />
  );

  // Picking a graph view closes an open file diff; the pinned right panel stays where it is.
  const pickGraph = (v: 'lanes' | 'explorer') => {
    window.dispatchEvent(new Event(CLOSE_DOCK_EVENT));
    setGraphView(v);
    if (!pinned && ws && wip) {
      setWip(false);
      setSideOpen(false);
      setModalOpen(false);
    }
  };
  const showSide = placement === 'sidebar' && (sideOpen || pinned);
  // Workspace: the toolbar spans the history column only, and the right panel rises into the space beside it.
  const lift = !!ws && showSide && !diffOpen;
  const toolbarRef = useRef<HTMLDivElement>(null);
  const [toolbarH, setToolbarH] = useState(0);
  useLayoutEffect(() => {
    const el = toolbarRef.current;
    if (!el) return;
    const ro = new ResizeObserver(() => setToolbarH(el.offsetHeight));
    ro.observe(el);
    setToolbarH(el.offsetHeight);
    return () => ro.disconnect();
  }, [lift]);
  const panelOpen = placement === 'sidebar' ? sideOpen : modalOpen;
  const pane = (
    <>
          {/* Not while a picked commit loads: its own header (with Back) follows a moment later, so this would only flash. */}
          {ws && !wip && !details && !selected && (
            <button className="ws-back" onClick={openWip} title="Back to your working changes (W)">
              <span className="ws-back-ico"><Icon name="edit" size={14} /></span>
              <span className="grow">
                {head.dirty ? (
                  <>
                    <strong>{head.dirty}</strong> working change{head.dirty === 1 ? '' : 's'} on {head.branch ?? 'HEAD'}
                  </>
                ) : (
                  <>Working tree clean on {head.branch ?? 'HEAD'}</>
                )}
              </span>
              <span className="small muted">← back</span>
            </button>
          )}
          {!selected && !wip && <EmptyState>Select a commit to see its details. Use ↑ / ↓ to move between commits.</EmptyState>}
          {details && (
            <>
              <CommitDetailHeader
                details={details}
                branch={selectedCommit?.branch ?? null}
                index={index}
                total={commits.length}
                onStep={navigate}
                onBack={ws && placement !== 'modal' ? openWip : undefined}
                dirty={head.dirty}
                onCopySha={() => copy(details.hash, 'Commit SHA')}
                onParent={(p) => setSelected(p)}
                canOpenParent={(p) => commits.some((c) => c.hash === p)}
                onAction={selectedCommit ? (a) => runAction(a, selectedCommit) : undefined}
                onMenu={
                  selectedCommit
                    ? (el) => {
                        const r = el.getBoundingClientRect();
                        setMenu({ x: r.left - 180, y: r.bottom + 4, commit: selectedCommit });
                      }
                    : undefined
                }
                onTitle={() => setShowInfo(true)}
                extra={<TagChips refs={details.refs} max={2} />}
              />
              {showInfo && (
                <Modal title={`Commit ${details.hash.slice(0, 7)}: ${details.subject}`} onClose={() => setShowInfo(false)}>
                <div className="cd-info in-modal">
                  {details.body && <pre className="commit-body compact">{details.body}</pre>}
                  <div className="cd-tiles">
                    <button className="cd-tile wide" onClick={() => copy(details.hash, 'Commit SHA')} title="Copy full SHA">
                      <span className="cd-k">Commit</span>
                      <span className="cd-v mono ellipsis">{details.hash}</span>
                      <span className="cd-act"><Icon name="copy" size={14} /></span>
                    </button>
                    <button className="cd-tile" onClick={() => copy(details.email, 'Email')} title={`Copy ${details.email}`}>
                      <span className="cd-k">Author</span>
                      <span className="cd-v ellipsis">{details.author}</span>
                      <span className="cd-sub ellipsis">{details.email}</span>
                    </button>
                    <div className="cd-tile" title={new Date(details.date).toLocaleString()}>
                      <span className="cd-k">Date</span>
                      <span className="cd-v">{relative(details.date)}</span>
                      <span className="cd-sub ellipsis">{new Date(details.date).toLocaleString()}</span>
                    </div>
                    {details.committer !== details.author && (
                      <div className="cd-tile">
                        <span className="cd-k">Committer</span>
                        <span className="cd-v ellipsis">{details.committer}</span>
                      </div>
                    )}
                    {selectedCommit?.branch && (
                      <div className="cd-tile">
                        <span className="cd-k">Made on</span>
                        <span className="cd-v">
                          <BranchChip name={selectedCommit.branch} />
                        </span>
                      </div>
                    )}
                    {mainRef && selectedCommit?.merged !== undefined && (
                      <div className={`cd-tile ${selectedCommit.merged ? 'ok' : 'warn'}`} title={selectedCommit.merged ? `${mainRef} contains this commit` : `Not merged into ${mainRef} yet`}>
                        <span className="cd-k">In {mainShort}</span>
                        <span className="cd-v">{selectedCommit.merged ? <><Icon name="ok" size={14} /> Merged</> : 'Not yet'}</span>
                      </div>
                    )}
                    <div className="cd-tile">
                      <span className="cd-k">Release</span>
                      <span className="cd-v">{selectedCommit?.releasedIn ? <ReleaseChip info={selectedCommit.releasedIn} full /> : <span className="muted">Unreleased</span>}</span>
                    </div>
                    <div className="cd-tile">
                      <span className="cd-k">{details.parents.length > 1 ? 'Parents' : 'Parent'}</span>
                      <span className="cd-v cd-parents">
                        {details.parents.length === 0 ? (
                          <span className="muted">First commit</span>
                        ) : (
                          details.parents.map((p) => {
                            const loaded = commits.some((c) => c.hash === p);
                            return (
                              <button key={p} className="cd-link mono" disabled={!loaded} onClick={() => setSelected(p)} title={loaded ? 'Go to parent' : 'Not in the loaded list'}>
                                {p.slice(0, 7)} →
                              </button>
                            );
                          })
                        )}
                      </span>
                      {details.isMerge && <span className="cd-sub">diff vs first parent</span>}
                    </div>
                    <div className="cd-tile">
                      <span className="cd-k">Changes</span>
                      <span className="cd-v mono">
                        {details.files.length} <span className="muted">files</span> <span className="text-ok">+{details.additions}</span> <span className="text-danger">−{details.deletions}</span>
                      </span>
                    </div>
                  </div>
                </div>
                </Modal>
              )}
              <CommitFilesExplorer repoId={repoId} files={details.files} diffs={details.diffs} atCommit={details.hash} baseRev={commits.find((c) => c.hash === details.hash)?.parents[0] ?? null} dialog={placement !== 'modal'} split={placement === 'modal'} compact={!!ws && placement !== 'modal'} context={`${details.hash.slice(0, 7)} · ${details.subject} — ${details.author}`} />
            </>
          )}
    </>
  );

  return (
    <RefActionsContext.Provider value={refActions}>
    <div className="content flush" style={{ flexDirection: 'column' }}>
      {/* Search commits and Lanes / Explorer sit above the history; hidden while a changed file is open. */}
      <div className={`history-toolbar ${ws ? 'ws-toolbar' : ''}`} ref={toolbarRef} hidden={diffOpen} style={diffOpen ? { display: 'none' } : lift ? { width: `max(360px, min(${100 - paneW}%, calc(100% - 340px)))`, boxSizing: 'border-box' } : undefined}>
        {ws?.railToggle}
        <HistoryQueryBar
          scope={scope}
          onScope={setScope}
          refs={refs}
          author={author}
          onAuthor={setAuthor}
          authors={authors}
          sinceDays={sinceDays}
          onSince={setSinceDays}
          text={searchInput}
          onText={setSearchInput}
          textMode={graphView === 'explorer' ? 'find' : 'filter'}
          onStep={graphView === 'explorer' ? (back) => setFindStep((f) => ({ n: f.n + 1, back })) : undefined}
          matches={graphView === 'explorer' ? bxInfo.matches : null}
          lanes={graphView === 'explorer' ? { all: bxInfo.lanes, hidden: bxHidden, solo: bxSolo, onChange: setLanes } : null}
        />
        <span className="grow" />
        {!ws && (
        <button
          className={`btn sm ${studio ? 'primary' : ''}`}
          onClick={() => setStudio(true)}
          title="Compare branches, tags or commits with a target"
        >
          <Icon name="swap" size={14} /> Compare
        </button>
        )}
        <Segmented
          label="Graph"
          value={diffOpen ? null : graphView}
          onChange={pickGraph}
          options={[
            { value: 'lanes', label: 'Linear', title: 'Linear: a commit list with the branch graph beside it' },
            { value: 'explorer', label: 'Graph', title: 'Graph: time left to right, one row per branch' },
          ]}
        />
        {!pinned && (
          <Segmented
            label="Where commit details open"
            value={panelOpen ? placement : null}
            options={[
              { value: 'sidebar', label: <Icon name="sidebar" />, name: 'Details in a resizable sidebar' },
              { value: 'modal', label: <Icon name="window" />, name: 'Details in a pop-up window (list uses the full width)' },
            ]}
            onChange={(v) => {
              // Clicking the active one hides the details; otherwise show them there.
              if (placement === v && panelOpen) {
                setSideOpen(false);
                setModalOpen(false);
                return;
              }
              setPlacement(v);
              setSideOpen(v === 'sidebar');
              setModalOpen(v === 'modal' && !!(selected || (ws && wip)));
              try {
                prefSet('gb.history.placement', v);
              } catch {
                /* per-viewer convenience */
              }
            }}
          />
        )}
      </div>
      {actions.undoBar}
      {studio && <CompareStudio repoId={repoId} initialSources={selected && !wip ? [selected] : []} initialTarget={refs?.current ?? null} onClose={() => setStudio(false)} />}
      <div className="split hist-split" ref={splitRef} style={{ gridTemplateColumns: showSide ? `minmax(360px, ${100 - paneW}%) ${ws ? 0 : 6}px minmax(${ws ? 340 : 0}px, 1fr)` : '1fr' }}>
        <div className={ws ? 'ws-center' : 'left-wrap'}>
        <div className={`left ${graphView === 'explorer' ? 'bx-host' : ''}`} ref={listRef}>
          {error && (
            <div style={{ padding: 12 }}>
              <ErrorPanel error={error} />
            </div>
          )}
          {loading && commits.length === 0 && !error && <Loading fill label="Reading history" />}
          {!loading && commits.length === 0 && !error && (ws && !ws.status?.headOid ? (
            <div className="ws-genesis">
              <div className="ws-genesis-dot" aria-hidden />
              <strong>No commits yet</strong>
              <span className="small muted">
                {head.dirty > 0
                  ? `${head.dirty} file${head.dirty === 1 ? '' : 's'} ready — stage and commit ${head.dirty === 1 ? 'it' : 'them'} on the right to start the history of ${ws.status?.branch ?? 'this branch'}.`
                  : 'Add or create files in this folder; they appear here, ready for the first commit.'}
              </span>
            </div>
          ) : (
            <EmptyState>No commits match these filters.</EmptyState>
          ))}
          {graphView === 'explorer' && commits.length > 0 && (
            <BranchExplorer
              commits={commits}
              headOid={head.oid}
              headBranch={head.detached ? null : head.branch}
              mainRef={mainRef}
              selected={selected}
              hasMore={hasMore}
              loading={loading}
              onSelect={(h) => clickCommit(h)}
              onMenu={(c, x, y) => setMenu({ x, y, commit: c })}
              onLoadMore={() => load(true)}
              onSwitch={(b) => refActions.switchTo(b, refs?.remotes.includes(b) && !refs.branches.includes(b) ? 'remote' : 'local')}
              find={/^\s*(on:|in:|@|#|-|\+|since:)/i.test(searchInput) ? '' : searchInput}
              findStep={findStep}
              hidden={bxHidden}
              solo={bxSolo}
              onLanes={setLanes}
              onInfo={setBxInfo}
            />
          )}
          {graphView === 'lanes' && <>
          {!ws && head.dirty > 0 && commits[0]?.hash === head.oid && (
            <div
              className={`commit-row wip-row ${ws && wip ? 'selected' : ''}`}
              style={{ height: ROW_H }}
              onClick={() => (ws ? openWip() : setRepoTab('changes'))}
              title={ws ? 'Review, stage and commit your working changes (W)' : 'Open Changes to review and commit'}
            >
              <svg width={graphWidth} height={ROW_H} className="graph-cell" fill="none" strokeWidth={2}>
                {commits[0]?.hash === head.oid && <line x1={laneX(rows[0]?.lane ?? 0)} y1={ROW_H / 2} x2={laneX(rows[0]?.lane ?? 0)} y2={ROW_H} stroke={color(rows[0]?.lane ?? 0)} strokeDasharray="3 3" />}
                <circle cx={laneX(rows[0]?.lane ?? 0)} cy={ROW_H / 2} r={9} className="g-wip" stroke={color(rows[0]?.lane ?? 0)} />
              </svg>
              <div className="commit-text">
                <div className="commit-subject ellipsis">
                  <span className="wip-pill"><Icon name="edit" size={14} /> {head.dirty}</span>
                  <em className="subject-text">Working changes</em>
                </div>
                <div className="small muted commit-meta">uncommitted on {head.branch ?? 'detached HEAD'} · click to review &amp; commit</div>
              </div>
            </div>
          )}
          {commits.map((c, i) => {
            // Consecutive commits made on the same branch form a run: its name is shown once, in a header
            // that folds the run away, and a rail in the branch colour runs down its rows.
            const run = runs[i];
            const runKey = run.key;
            const runStart = run.start === i;
            const runLen = run.len;
            const startHash = commits[run.start].hash;
            const folded = !!runKey && foldedRuns.has(startHash);
            const lastInRun = i === run.start + run.len - 1;
            const lc = runKey ? branchColor(runKey) : color(rows[i].lane);
            // The run header names the branch; a row repeats it only for other branches pointing here.
            const runSlash = runKey.indexOf('/');
            const runShort = runSlash > 0 && remoteNames.has(runKey.slice(0, runSlash)) ? runKey.slice(runSlash + 1) : runKey;
            const runOnRemote =
              runStart && !!runKey && (runShort !== runKey || commits.slice(run.start, run.start + run.len).some((x) => x.refs.some((r) => { const k = r.replace(/^HEAD -> /, ''); const sl = k.indexOf('/'); return sl > 0 && remoteNames.has(k.slice(0, sl)) && k.slice(sl + 1) === runShort; })));
            return (
            <Fragment key={c.hash}>
            {runStart && runKey && (
              <button
                className={`run-head ${folded ? 'folded' : ''}`}
                style={{ ['--lc' as string]: lc }}
                onClick={() => toggleRun(startHash)}
                onDoubleClick={() => refActions.switchTo(runKey, refs?.remotes.includes(runKey) && !refs.branches.includes(runKey) ? 'remote' : 'local')}
                title={`${folded ? 'Click to show' : 'Click to fold'} · double-click to check out ${runKey}`}
              >
                <span className="run-caret">▾</span>
                <BranchChip name={runShort} />
                {runOnRemote && (
                  <span className="run-cloud" title={`${runShort} is on the remote`} aria-label="On the remote">
                    <svg viewBox="0 0 16 16" width="14" height="14" fill="currentColor" aria-hidden><path d="M4.5 13a3.5 3.5 0 0 1-.4-7A4.5 4.5 0 0 1 12.8 6.6 3.2 3.2 0 0 1 12 13z" /></svg>
                  </span>
                )}
                {run.allMerged && mainRef && !onMain(c) && <MergedMark main={mainRef} />}
                <span className="run-n">
                  {runLen} commit{runLen === 1 ? '' : 's'}
                </span>
              </button>
            )}
            {!folded && (
            <div
              data-hash={c.hash}
              aria-current={selected === c.hash || undefined}
              className={`commit-row ${c.hash === head.oid ? 'is-head' : ''} ${hoverBranch && c.branch === hoverBranch ? 'lane-hl' : ''} ${selected === c.hash ? 'selected' : ''}`}
              style={{ height: CROW_H, ['--lc' as string]: lc }}
              onClick={() => clickCommit(c.hash)}
              onContextMenu={(e) => {
                e.preventDefault();
                setMenu({ x: e.clientX, y: e.clientY, commit: c });
              }}
              onMouseEnter={() => c.branch && setHoverBranch(c.branch)}
              onMouseLeave={() => setHoverBranch(null)}
            >
              <span className={`cr-rail ${runStart ? 'first' : ''} ${lastInRun ? 'last' : ''}`} aria-hidden>
                <i className={c.parents.length > 1 ? 'merge' : ''} />
              </span>
              <div className="cr">
                {c.refs.length > 0 && (
                  <span className="ref-group">
                    <RefPills refs={c.refs} laneColor={color(rows[i].lane)} remotes={remoteNames} hide={runKey ? runShort : null} />
                  </span>
                )}
                <span className="cr-subject" title={c.subject}>
                  {c.subject}
                </span>
                <span className="cr-meta">
                  {c.merged && mainRef && !onMain(c) && !run.allMerged && (
                    <span className="cr-merged" title={`Already merged into ${mainRef}`}>
                      <Icon name="ok" size={14} />
                    </span>
                  )}
                  <TagChips refs={c.refs} />
                  {c.releasedIn && !listTags.has(c.releasedIn.tag) && commits[i - 1]?.releasedIn?.tag !== c.releasedIn.tag && <ReleaseChip info={c.releasedIn} />}
                  {c.parents.length > 1 && (
                    <span className="cr-merge" title="Merge commit">
                      <Icon name="fork" size={14} />
                    </span>
                  )}
                  <Avatar name={c.author} title={`${c.author} <${c.email}>`} />
                  <span className="cr-time" title={new Date(c.date).toLocaleString()}>
                    {shortAgo(c.date)}
                  </span>
                  <span
                    className="mono cr-sha copyable"
                    title="Click to copy the full commit id"
                    onClick={(e) => {
                      e.stopPropagation();
                      void copy(c.hash, 'Commit id');
                    }}
                  >
                    {c.shortHash}
                  </span>
                </span>
              </div>
            </div>
            )}
            </Fragment>
            );
          })}
          {loading && commits.length > 0 && <Loading size="sm" label="Reading older commits" />}
          {hasMore && !loading && <AutoMore root={listRef} onMore={() => void load(true)} />}
          </>}
        </div>
        {/* A working change opens here, over the graph, where it can be staged. */}
        <div className="ws-diff-host" ref={setDiffHost} />
        </div>

        {showSide && (
          <>
            <div
              className="hist-resizer"
              title="Drag to resize · double-click to reset"
              onDoubleClick={() => setPaneW(ws ? 36 : 54)}
              onMouseDown={(e) => {
                e.preventDefault();
                const box = splitRef.current?.getBoundingClientRect();
                if (!box) return;
                // The Changes panel resizes a little (30–42% of the width); other views keep the wide range.
                const [lo, hi] = ws ? [30, 42] : [28, 72];
                const move = (ev: MouseEvent) => setPaneW(Math.max(lo, Math.min(hi, ((box.right - ev.clientX) / box.width) * 100)));
                const up = () => {
                  window.removeEventListener('mousemove', move);
                  window.removeEventListener('mouseup', up);
                  document.body.classList.remove('resizing');
                };
                document.body.classList.add('resizing');
                window.addEventListener('mousemove', move);
                window.addEventListener('mouseup', up);
              }}
            />
            {ws && wip ? (
              <div className="right ws-pane rise" style={ws ? { marginTop: `calc(-1 * (var(--repo-bar-h, 0px) + ${lift ? toolbarH : 0}px))`, ['--rise-h' as string]: `calc(var(--repo-bar-h, 0px) + ${lift ? toolbarH : 0}px)` } : undefined}>{wipPane}</div>
            ) : (
              <div className={`right ${ws ? 'rise' : ''}`} style={{ padding: 16, ...(ws ? { marginTop: `calc(-1 * (var(--repo-bar-h, 0px) + ${lift ? toolbarH : 0}px))`, ['--rise-h' as string]: `calc(var(--repo-bar-h, 0px) + ${lift ? toolbarH : 0}px)` } : {}) }}>
                {pane}
              </div>
            )}
          </>
        )}
      </div>
      {placement === 'modal' && modalOpen && ws && wip && (
        <Modal title={`Working changes${ws.status?.branch ? ` · ${ws.status.branch}` : ''}`} icon={<Icon name="edit" />} size={wsClean ? 'sm' : 'full'} flush onClose={() => setModalOpen(false)}>
          <div className="wip-modal">
            <ChangesPage status={ws.status} reload={ws.reload} error={ws.error} tree />
          </div>
        </Modal>
      )}
      {placement === 'modal' && modalOpen && !wip && selected && (
        <Modal
          title={selectedCommit ? `${selectedCommit.shortHash} · ${selectedCommit.subject}` : 'Commit'}
          icon={<Icon name="commit" />}
          size="full" flush
          onClose={() => setModalOpen(false)}
        >
          <div className="hist-modal-body hist-modal-split">{pane}</div>
        </Modal>
      )}
      {menu && (
        <CommitMenu
          x={menu.x}
          y={menu.y}
          commit={menu.commit}
          current={head.detached ? null : head.branch}
          headHash={head.oid}
          onAction={(a, opts) => runAction(a, menu.commit, opts)}
          onClose={() => setMenu(null)}
        />
      )}
      {actions.dialog}
      {switching && (
        <SwitchBranchDialog
          repoId={repoId}
          target={switching.target}
          kind={switching.kind}
          onClose={() => setSwitching(null)}
          onDone={() => {
            setSwitching(null);
            bump();
          }}
        />
      )}
    </div>
    </RefActionsContext.Provider>
  );
}

/** Loads the next page as soon as the end of the list scrolls into view; the button is the fallback. */
function AutoMore({ root, onMore }: { root: React.RefObject<HTMLDivElement | null>; onMore: () => void }) {
  const ref = useRef<HTMLDivElement>(null);
  const more = useRef(onMore);
  more.current = onMore;
  useEffect(() => {
    const el = ref.current;
    if (!el || typeof IntersectionObserver === 'undefined') return;
    const io = new IntersectionObserver((e) => e.some((x) => x.isIntersecting) && more.current(), { root: root.current, rootMargin: '600px 0px' });
    io.observe(el);
    return () => io.disconnect();
  }, [root]);
  return (
    <div ref={ref} style={{ padding: 12 }}>
      <button className="btn block cancel" onClick={onMore}>
        Load older commits
      </button>
    </div>
  );
}

/** "now", "8m", "3h", "2d", "5w", then the date — compact enough for a one-line row. */
function shortAgo(iso: string): string {
  const t = Date.parse(iso);
  if (Number.isNaN(t)) return '';
  const m = Math.max(0, Math.round((Date.now() - t) / 60_000));
  if (m < 1) return 'now';
  if (m < 60) return `${m}m`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h}h`;
  const d = Math.round(h / 24);
  if (d < 14) return `${d}d`;
  if (d < 70) return `${Math.round(d / 7)}w`;
  return new Date(t).toLocaleDateString(undefined, { month: 'short', day: 'numeric', ...(d > 330 ? { year: '2-digit' } : {}) });
}
