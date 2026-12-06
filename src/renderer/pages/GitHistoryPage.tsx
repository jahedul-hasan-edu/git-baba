import { Fragment, useCallback, useContext, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { layoutGraph } from '../../shared/graphLayout';
import type { CommitDetails, CommitStatFile, CompareResult, FriendlyError, GraphCommit, HistoryQuery, HistoryScope, RepoStatus } from '../../shared/types';
import { ChangesPage } from './ChangesPage';
import { CleanSlate } from './changes/CleanSlate';
import { relative } from '../components/FileDiffList';
import { ErrorPanel } from '../components/ErrorPanel';
import { Skeleton } from '../components/Skeleton';
import { CompareStudio } from './history/CompareStudio';
import { announceFilter, CLEAR_EVENT, JUMP_EVENT, takeJump } from '../services/jump';
import { call, toFriendly } from '../services/api';
import { useApp } from '../state/AppState';

import { useCommitActions, type CommitAction } from './history/CommitActions';
import { CommitDetailHeader } from './history/CommitDetailHeader';
import { CommitFilesExplorer } from './history/CommitFilesExplorer';
import { CommitMenu, type CompareKind } from './history/CommitMenu';
import { Face, faceColors, faceInitial } from '../components/github/Face';
import { CLOSE_DOCK_EVENT } from '../services/dock';
import { HistoryQueryBar } from './history/HistoryQueryBar';
import { BranchExplorer } from './history/BranchExplorer';
import { RefActionsContext, RefChip, type RefActions } from './history/RefChip';
import { Modal } from '../components/Modal';
import { SwitchBranchDialog } from '../dialogs/BranchDialogs';
import { onCompareRequest } from '../services/compareRequest';
import { useNavMode } from '../services/navMode';

const ROW_H = 58;
/** One-line commit rows. */
const CROW_H = 38;
const LANE_W = 20;
const COLORS = ['#5b8cff', '#3ecf8e', '#f5b84a', '#ff6b6b', '#b18cff', '#6cc4ff', '#ff9f6b', '#9fd36b'];
const laneX = (i: number) => i * LANE_W + LANE_W / 2;
const color = (i: number) => COLORS[i % COLORS.length];
/** Stable colour per branch name, so the same branch reads the same everywhere in the list. */
const branchColor = (name: string) => {
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) >>> 0;
  return COLORS[h % COLORS.length];
};

function BranchChip({ name }: { name: string; title?: string }) {
  const remote = /^[^/]+\/./.test(name) && name.startsWith('origin/');
  return <RefChip name={name} kind={remote ? 'remote' : 'made-on'} color={branchColor(name)} title={`Made on ${name} — click for actions`} />;
}

function MergedMark({ main }: { main: string }) {
  return (
    <span className="merged-mark" title={`Already merged into ${main}`}>
      ✓ in {main.replace(/^origin\//, '')}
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
        <RefChip key={t} name={t} kind="tag" color="#f5b84a" />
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
      📦 {info.exact ? info.tag : `in ${info.tag}`}
    </span>
  );
}

type Slot = 'A' | 'B';
const DRAG_MIME = 'application/x-gitbaba-commit';

/** Drop target for one side of a comparison. */
function CompareSlot({ slot, commit, active, onDropHash, onClear }: { slot: Slot; commit: GraphCommit | null; active: boolean; onDropHash: (hash: string) => void; onClear: () => void }) {
  const [over, setOver] = useState(false);
  return (
    <div
      className={`cmp-slot ${commit ? 'filled' : ''} ${over ? 'over' : ''} ${active ? 'armed' : ''}`}
      onDragOver={(e) => {
        if (!e.dataTransfer.types.includes(DRAG_MIME)) return;
        e.preventDefault();
        e.dataTransfer.dropEffect = 'link';
        setOver(true);
      }}
      onDragLeave={() => setOver(false)}
      onDrop={(e) => {
        e.preventDefault();
        setOver(false);
        const h = e.dataTransfer.getData(DRAG_MIME);
        if (h) onDropHash(h);
      }}
    >
      <span className={`cmp-letter ${slot}`}>{slot}</span>
      {commit ? (
        <div className="cmp-body">
          <div className="mono small">{commit.shortHash}</div>
          <div className="ellipsis small">{commit.subject}</div>
        </div>
      ) : (
        <div className="cmp-body muted small">{slot === 'A' ? 'Drop the base (older) commit here' : 'Drop the commit to compare with'}</div>
      )}
      {commit && (
        <button className="cmp-x" title="Clear" onClick={onClear}>
          ✕
        </button>
      )}
    </div>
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
      const s = localStorage.getItem('gb.ws.scope');
      return s === 'current' || s === 'all' || s === 'remotes' || s === 'tags' ? s : 'all';
    } catch {
      return 'all';
    }
  });
  const setScope = (s: string) => {
    setScopeRaw(s);
    if (ws && !s.startsWith('ref:'))
      try {
        localStorage.setItem('gb.ws.scope', s);
      } catch {
        /* per-viewer convenience */
      }
  };
  // Workspace: the right pane shows the working changes until a commit is opened.
  const [wip, setWip] = useState(!!ws);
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
      return new Set(JSON.parse(localStorage.getItem('gb.bx.hidden') ?? '[]') as string[]);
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
      localStorage.setItem('gb.bx.hidden', JSON.stringify([...h]));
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
  const [selected, setSelected] = useState<string | null>(() => lastHist(repoId)?.selected ?? null);
  const [details, setDetails] = useState<CommitDetails | null>(null);
  const [showInfo, setShowInfo] = useState(false);
  const [compareMode, setCompareMode] = useState(false);
  const [slots, setSlots] = useState<[string | null, string | null]>([null, null]);
  const [dragging, setDragging] = useState<string | null>(null);
  const [studio, setStudio] = useState(false);
  /** Which graph draws the history: the lane list, or the Branch Explorer (time left → right, a row per branch). */
  const [graphView, setGraphViewRaw] = useState<'lanes' | 'explorer'>(() => {
    try {
      // Explorer is the default; "lanes" only when the user picked it.
      return localStorage.getItem('gb.graph.view2') === 'lanes' ? 'lanes' : 'explorer';
    } catch {
      return 'explorer';
    }
  });
  const setGraphView = (v: 'lanes' | 'explorer') => {
    setGraphViewRaw(v);
    try {
      localStorage.setItem('gb.graph.view2', v);
    } catch {
      /* per-viewer convenience */
    }
  };
  // The tab bar's Compare button opens the Compare window here.
  const openStudio = useRef<() => void>(() => undefined);
  const [dropOn, setDropOn] = useState<string | null>(null);
  const pair = slots.filter((h): h is string => !!h);
  const [comparison, setComparison] = useState<CompareResult | null>(null);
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
      return localStorage.getItem('gb.history.placement') === 'modal' ? 'modal' : 'sidebar';
    } catch {
      return 'sidebar';
    }
  });
  const [paneW, setPaneW] = useState<number>(() => {
    try {
      // The workspace keeps the graph wider by default: the rail already takes room on the left.
      const saved = Number(localStorage.getItem(ws ? 'gb.ws.paneW' : 'gb.history.paneW')) || (ws ? 36 : 54);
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
      localStorage.setItem(ws ? 'gb.ws.paneW' : 'gb.history.paneW', String(Math.round(paneW)));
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
      setSelected((s) => (s && c.commits.some((x) => x.hash === s) ? s : c.selected));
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
      setComparison(null);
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
      if (e.key === 'ArrowDown' || e.key === 'j') {
        e.preventDefault();
        navigate(1);
      }
      if (e.key === 'ArrowUp' || e.key === 'k') {
        e.preventDefault();
        navigate(-1);
      }
      if (document.querySelector('.modal-backdrop, .cm')) return;
      if (ws && e.key === 'w' && !e.ctrlKey && !e.metaKey && !e.altKey) {
        e.preventDefault();
        return openWip();
      }
      if (ws && e.key === 'Escape' && !wip && selected && !comparison && !compareMode && !document.querySelector('.ws-diff, .fx-dock')) {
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
  }, [navigate, index, commits]);

  // A branch or tag picked in the rail: open its tip commit, showing that ref if it is not loaded.
  const openFocus = useCallback(
    (f: GraphFocus) => {
      if (!commits.some((c) => c.hash === f.oid)) return false;
      setWip(false);
      setSelected(f.oid);
      setComparison(null);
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
      setComparison(null);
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
    setComparison(null);
    // Pop-up placement: the working changes open in their own window (tree + commit on the left, diff on the right).
    setModalOpen(placement === 'modal');
  };

  const clickCommit = (hash: string) => {
    setWip(false);
    if (compareMode) {
      setSlots(([a, b]) => (a === hash ? [null, b] : b === hash ? [a, null] : !a ? [hash, b] : [a, hash]));
      return;
    }
    setSelected(hash);
    setComparison(null);
    setSideOpen(placement === 'sidebar');
    if (placement === 'modal') setModalOpen(true);
  };

  const pos = (h: string) => commits.findIndex((c) => c.hash === h);
  /** Older of the two first, so the diff reads "from A to B". */
  const oriented = (x: string, y: string): [string, string] => (pos(x) >= pos(y) ? [x, y] : [y, x]);

  const runCompare = async (a = slots[0], b = slots[1]) => {
    if (!a || !b || a === b) return;
    try {
      setComparison(await call('graph:compare', { repoId, from: a, to: b }));
      setSelected(null);
      setWip(false);
      setSideOpen(placement === 'sidebar');
      if (placement === 'modal') setModalOpen(true);
    } catch (err) {
      showError(err);
    }
  };

  const copy = async (text: string, what: string) => {
    try {
      await call('app:copyText', { text });
      toast(`${what} copied`);
    } catch (err) {
      showError(err);
    }
  };

  // Both sides filled (by click, drag or drop): compare straight away.
  useEffect(() => {
    if (compareMode && slots[0] && slots[1] && slots[0] !== slots[1]) void runCompare(slots[0], slots[1]);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [compareMode, slots[0], slots[1]]);

  const dropToSlot = (slot: Slot, hash: string) => {
    setCompareMode(true);
    setSlots(([a, b]) => (slot === 'A' ? [hash, b === hash ? null : b] : [a === hash ? null : a, hash]));
  };
  const exitCompare = () => {
    setCompareMode(false);
    setSlots([null, null]);
    setComparison(null);
  };
  openStudio.current = () => {
    if (compareMode) exitCompare();
    setStudio(true);
  };
  useEffect(() => onCompareRequest(() => openStudio.current()), []);
  const compareFromMenu = (k: CompareKind, c: GraphCommit) => {
    if (k === 'A' || k === 'B') return dropToSlot(k, c.hash);
    const other = k === 'selected' ? selected : k === 'head' ? head.oid : c.parents[0];
    if (!other) return;
    exitCompare();
    // Older side first: the parent, or whichever of the two is lower in the list.
    const [a, b] = k === 'parent' ? [other, c.hash] : pos(other) === -1 ? [c.hash, other] : oriented(other, c.hash);
    void runCompare(a, b);
  };
  const slotCommit = (h: string | null | undefined) => (h ? commits.find((c) => c.hash === h) ?? null : null);

  // Commits between the two compared ones, highlighted as a range in the list.
  const range = useMemo(() => {
    if (!comparison) return null;
    const i = commits.findIndex((c) => c.hash === comparison.from.hash);
    const j = commits.findIndex((c) => c.hash === comparison.to.hash);
    if (i === -1 || j === -1) return null;
    return { lo: Math.min(i, j), hi: Math.max(i, j) };
  }, [comparison, commits]);

  useEffect(() => {
    if (!compareMode) return;
    const onKey = (e: KeyboardEvent) => e.key === 'Escape' && !menu && exitCompare();
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [compareMode, menu]);

  const mainShort = mainRef?.replace(/^origin\//, '') ?? null;
  const onMain = (c: GraphCommit) => !!c.branch && (c.branch === mainRef || c.branch === mainShort);
  /** Tags on loaded commits: a row then never repeats one as "in <tag>" — the tagged commit already shows it. */
  const listTags = useMemo(() => new Set(commits.flatMap((c) => c.refs.filter((r) => r.startsWith('tag: ')).map((r) => r.slice(5)))), [commits]);
  const selectedCommit = selected ? commits.find((c) => c.hash === selected) ?? null : null;

  const countBy = (files: CommitStatFile[], s: CommitStatFile['status']) => files.filter((f) => f.status === s).length;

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
          {ws && !wip && (comparison || (!details && !selected)) && (
            <button className="ws-back" onClick={openWip} title="Back to your working changes (W)">
              <span className="ws-back-ico">✎</span>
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
          {comparison && (
            <>
              <div className="row mb">
                <h2 className="grow" style={{ margin: 0 }}>
                  Compare
                </h2>
                <button className="btn sm" title="Swap direction (B → A)" onClick={() => (compareMode ? setSlots([comparison.to.hash, comparison.from.hash]) : void runCompare(comparison.to.hash, comparison.from.hash))}>
                  ⇄ Swap
                </button>
                <button className="btn sm" onClick={exitCompare}>
                  Close comparison
                </button>
              </div>
              <div className="card">
                <div className="mono">
                  {comparison.from.shortHash} <span className="muted">{comparison.from.subject}</span>
                </div>
                <div className="muted small">vs</div>
                <div className="mono">
                  {comparison.to.shortHash} <span className="muted">{comparison.to.subject}</span>
                </div>
                {range && (
                  <div className="small muted mt">
                    {range.hi - range.lo} commit(s) apart — the range is highlighted in the list
                    {slotCommit(comparison.from.hash)?.releasedIn?.tag !== slotCommit(comparison.to.hash)?.releasedIn?.tag && (
                      <>
                        {' '}· {slotCommit(comparison.from.hash)?.releasedIn?.tag ?? 'unreleased'} → {slotCommit(comparison.to.hash)?.releasedIn?.tag ?? 'unreleased'}
                      </>
                    )}
                  </div>
                )}
                {range && range.hi > range.lo && (
                  <div className="range-ribbon" title="Commits in this range — click one to open it">
                    <span className="cmp-letter A">A</span>
                    <div className="range-track">
                      {commits
                        .slice(range.lo, range.hi + 1)
                        .reverse()
                        .slice(0, 40)
                        .map((c) => (
                          <button
                            key={c.hash}
                            className="range-dot"
                            style={faceColors(c.author)}
                            title={`${c.shortHash} · ${c.subject}\n${c.author} · ${relative(c.date)}`}
                            onClick={() => {
                              exitCompare();
                              setSelected(c.hash);
                            }}
                          >
                            {faceInitial(c.author)}
                          </button>
                        ))}
                      {range.hi - range.lo + 1 > 40 && <span className="small muted">+{range.hi - range.lo + 1 - 40}</span>}
                    </div>
                    <span className="cmp-letter B">B</span>
                  </div>
                )}
                <div className="row mt">
                  <span className="badge">{comparison.files.length} files changed</span>
                  <span className="badge ok">+{comparison.additions}</span>
                  <span className="badge danger">−{comparison.deletions}</span>
                  <span className="small muted">
                    {countBy(comparison.files, 'added')} added · {countBy(comparison.files, 'deleted')} removed · {countBy(comparison.files, 'modified')} modified · {countBy(comparison.files, 'renamed')} renamed
                  </span>
                </div>
              </div>
              <CommitFilesExplorer repoId={repoId} files={comparison.files} diffs={comparison.diffs} atCommit={comparison.to.hash} baseRev={comparison.from.hash} dockHost={placement === 'modal' ? undefined : diffHost} split={placement === 'modal'} context={`Compare ${comparison.from.shortHash} → ${comparison.to.shortHash}`} />
            </>
          )}
          {!comparison && !selected && !wip && <div className="empty">Select a commit to see its details. Use ↑ / ↓ to move between commits.</div>}
          {!comparison && details && (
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
                      <span className="cd-act">⧉</span>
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
                        <span className="cd-v">{selectedCommit.merged ? '✓ Merged' : 'Not yet'}</span>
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
              <CommitFilesExplorer repoId={repoId} files={details.files} diffs={details.diffs} atCommit={details.hash} baseRev={commits.find((c) => c.hash === details.hash)?.parents[0] ?? null} dockHost={placement === 'modal' ? undefined : diffHost} split={placement === 'modal'} compact={!!ws && placement !== 'modal'} context={`${details.hash.slice(0, 7)} · ${details.subject} — ${details.author}`} />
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
          className={`btn sm ${compareMode || studio ? 'primary' : ''}`}
          onClick={() => {
            if (compareMode) exitCompare();
            setStudio(true);
          }}
          title="Compare branches, tags or commits with a target (tip: drag one commit onto another for a quick compare)"
        >
          ⇄ Compare
        </button>
        )}
        <div className="hd-seg graph-view-seg" role="tablist" aria-label="Graph">
          <button role="tab" aria-selected={!diffOpen && graphView === 'lanes'} className={!diffOpen && graphView === 'lanes' ? 'on' : ''} onClick={() => pickGraph('lanes')} title="Linear: a commit list with the branch graph beside it">
            Linear
          </button>
          <button role="tab" aria-selected={!diffOpen && graphView === 'explorer'} className={!diffOpen && graphView === 'explorer' ? 'on' : ''} onClick={() => pickGraph('explorer')} title="Graph: time left to right, one row per branch">
            Graph
          </button>
        </div>
        {!pinned && (
        <div className="seg" title="Where commit details open">
          {(
            [
              ['sidebar', '▥', 'Details in a resizable sidebar'],
              ['modal', '⧉', 'Details in a pop-up window (list uses the full width)'],
            ] as ['sidebar' | 'modal', string, string][]
          ).map(([v, ico, t]) => (
            <button
              key={v}
              className={placement === v && panelOpen ? 'on' : ''}
              title={t}
              onClick={() => {
                // Clicking the active one hides the details; otherwise show them there.
                if (placement === v && panelOpen) {
                  setSideOpen(false);
                  setModalOpen(false);
                  return;
                }
                setPlacement(v);
                setSideOpen(v === 'sidebar');
                setModalOpen(v === 'modal' && !!(selected || comparison || (ws && wip)));
                try {
                  localStorage.setItem('gb.history.placement', v);
                } catch {
                  /* per-viewer convenience */
                }
              }}
            >
              {ico}
            </button>
          ))}
        </div>
        )}
      </div>
      {actions.undoBar}
      {studio && <CompareStudio repoId={repoId} initialSources={selected && !wip ? [selected] : []} initialTarget={refs?.current ?? null} onClose={() => setStudio(false)} />}
      {(compareMode || dragging) && (
        <div className={`cmp-tray ${dragging ? 'dragging' : ''}`}>
          <CompareSlot slot="A" commit={slotCommit(slots[0])} active={compareMode && !slots[0]} onDropHash={(h) => dropToSlot('A', h)} onClear={() => setSlots(([, y]) => [null, y])} />
          <button className="btn sm ghost cmp-swap" title="Swap A and B" disabled={!slots[0] && !slots[1]} onClick={() => setSlots(([x, y]) => [y, x])}>
            ⇄
          </button>
          <CompareSlot slot="B" commit={slotCommit(slots[1])} active={compareMode && !!slots[0] && !slots[1]} onDropHash={(h) => dropToSlot('B', h)} onClear={() => setSlots(([x]) => [x, null])} />
          <div className="cmp-hint small muted grow">
            {dragging
              ? 'Drop on A or B — or straight onto another commit to compare the two'
              : pair.length < 2
                ? 'Click commits or drag them here · drag a commit onto another to compare instantly · Esc to exit'
                : 'Comparing — drop another commit to change a side'}
          </div>
          {compareMode && (
            <button className="btn sm" onClick={exitCompare}>
              Done
            </button>
          )}
        </div>
      )}
      <div className="split hist-split" ref={splitRef} style={{ gridTemplateColumns: showSide ? `minmax(360px, ${100 - paneW}%) ${ws ? 0 : 6}px minmax(${ws ? 340 : 0}px, 1fr)` : '1fr' }}>
        <div className={ws ? 'ws-center' : 'left-wrap'}>
        <div className={`left ${graphView === 'explorer' ? 'bx-host' : ''}`} ref={listRef}>
          {error && (
            <div style={{ padding: 12 }}>
              <ErrorPanel error={error} />
            </div>
          )}
          {loading && commits.length === 0 && !error && <Skeleton kind="graph" rows={16} label="Reading history" />}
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
            <div className="empty">No commits match these filters.</div>
          ))}
          {graphView === 'explorer' && commits.length > 0 && (
            <BranchExplorer
              commits={commits}
              headOid={head.oid}
              headBranch={head.detached ? null : head.branch}
              mainRef={mainRef}
              selected={selected}
              pair={compareMode ? slots.filter((h): h is string => !!h) : []}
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
                  <span className="wip-pill">✎ {head.dirty}</span>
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
              className={`commit-row ${c.hash === head.oid ? 'is-head' : ''} ${hoverBranch && c.branch === hoverBranch ? 'lane-hl' : ''} ${selected === c.hash ? 'selected' : ''} ${pair.includes(c.hash) ? 'paired' : ''} ${range && i >= range.lo && i <= range.hi ? 'in-range' : ''} ${dragging === c.hash ? 'drag-src' : ''} ${dropOn === c.hash ? 'drop-on' : ''}`}
              style={{ height: CROW_H, ['--lc' as string]: lc }}
              onClick={() => clickCommit(c.hash)}
              draggable
              onDragStart={(e) => {
                e.dataTransfer.setData(DRAG_MIME, c.hash);
                e.dataTransfer.setData('text/plain', c.hash);
                e.dataTransfer.effectAllowed = 'link';
                setDragging(c.hash);
              }}
              onDragEnd={() => {
                setDragging(null);
                setDropOn(null);
              }}
              onDragOver={(e) => {
                if (!dragging || dragging === c.hash) return;
                e.preventDefault();
                e.dataTransfer.dropEffect = 'link';
                if (dropOn !== c.hash) setDropOn(c.hash);
              }}
              onDragLeave={() => dropOn === c.hash && setDropOn(null)}
              onDrop={(e) => {
                e.preventDefault();
                const h = e.dataTransfer.getData(DRAG_MIME);
                setDropOn(null);
                setDragging(null);
                if (!h || h === c.hash) return;
                setCompareMode(true);
                setSlots(oriented(h, c.hash));
              }}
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
                {compareMode && (slots[0] === c.hash || slots[1] === c.hash) && <span className={`cmp-letter sm ${slots[0] === c.hash ? 'A' : 'B'}`}>{slots[0] === c.hash ? 'A' : 'B'}</span>}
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
                      ✓
                    </span>
                  )}
                  <TagChips refs={c.refs} />
                  {c.releasedIn && !listTags.has(c.releasedIn.tag) && commits[i - 1]?.releasedIn?.tag !== c.releasedIn.tag && <ReleaseChip info={c.releasedIn} />}
                  {c.parents.length > 1 && (
                    <span className="cr-merge" title="Merge commit">
                      ⑂
                    </span>
                  )}
                  <Face login={c.author} size={22} title={`${c.author} <${c.email}>`} />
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
          {loading && commits.length > 0 && <Skeleton kind="graph" rows={4} label="Loading older commits" />}
          {hasMore && !loading && <AutoMore root={listRef} onMore={() => void load(true)} />}
          </>}
        </div>
        {/* A changed file (working or committed) opens here, over the graph, so the diff gets the room it needs. */}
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
        <Modal title={`Working changes${ws.status?.branch ? ` · ${ws.status.branch}` : ''}`} icon="✎" size="wide" onClose={() => setModalOpen(false)}>
          <div className="wip-modal">
            <ChangesPage status={ws.status} reload={ws.reload} error={ws.error} tree />
          </div>
        </Modal>
      )}
      {placement === 'modal' && modalOpen && !wip && (comparison || selected) && (
        <Modal
          title={comparison ? 'Compare commits' : selectedCommit ? `${selectedCommit.shortHash} · ${selectedCommit.subject}` : 'Commit'}
          icon={comparison ? '⇄' : '◉'}
          size="wide"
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
          selected={selected}
          onAction={(a, opts) => runAction(a, menu.commit, opts)}
          onCompare={(k) => compareFromMenu(k, menu.commit)}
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
