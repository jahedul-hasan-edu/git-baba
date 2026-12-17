import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { parseConflictMarkers, resolveConflicts, type ConflictChoice, type ConflictSegment } from '../../shared/conflicts';
import type { ConflictFile, ConflictOverview, RepoStatus, SwitchSession } from '../../shared/types';
import { Modal, Spinner } from '../components/Modal';
import { CommitDialog } from '../dialogs/CommitDialog';
import { ConfirmDialog } from '../dialogs/ConfirmDialog';
import { call } from '../services/api';
import { useApp } from '../state/AppState';

type Pick3 = 'ours' | 'theirs' | 'both';
type Choices = Record<string, Record<number, Pick3>>;
type OverviewFile = ConflictOverview['files'][number];
/** A file in the tree: still conflicted, already resolved, or merged cleanly by Git. */
interface TreeFile {
  path: string;
  kind: 'conflict' | 'resolved' | 'merged';
}

/** Block decisions are kept per repository until "Confirm merge" (they survive leaving the page). */
const decisions = new Map<string, Choices>();

const Svg = ({ d, size = 14 }: { d: ReactNode; size?: number }) => (
  <svg width={size} height={size} viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth="1.9" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
    {d}
  </svg>
);
const IC = {
  up: <path d="M6 15l6-6 6 6" />,
  down: <path d="M6 9l6 6 6-6" />,
  left: <path d="M15 6l-6 6 6 6" />,
  right: <path d="M5 12h14M13 6l6 6-6 6" />,
  more: (
    <>
      <circle cx="12" cy="5" r="1.2" />
      <circle cx="12" cy="12" r="1.2" />
      <circle cx="12" cy="19" r="1.2" />
    </>
  ),
  check: <path d="M5 12.5l4.5 4.5L19 7.5" />,
  folder: <path d="M3 6.5A1.5 1.5 0 0 1 4.5 5h4.6l2 2h8.4A1.5 1.5 0 0 1 21 8.5v9A1.5 1.5 0 0 1 19.5 19h-15A1.5 1.5 0 0 1 3 17.5z" />,
};

const splitLines = (t: string) => (t === '' ? [] : t.replace(/\r?\n$/, '').split(/\r?\n/));

interface Folder {
  name: string;
  path: string;
  folders: Map<string, Folder>;
  files: TreeFile[];
}
/** The same folder tree as History's files: single-child folder chains are squashed ("src/components"). */
function buildTree(files: TreeFile[]): Folder {
  const root: Folder = { name: '', path: '', folders: new Map(), files: [] };
  for (const f of files) {
    let node = root;
    for (const part of f.path.split('/').slice(0, -1)) {
      const path = node.path ? `${node.path}/${part}` : part;
      let next = node.folders.get(part);
      if (!next) node.folders.set(part, (next = { name: part, path, folders: new Map(), files: [] }));
      node = next;
    }
    node.files.push(f);
  }
  const squash = (n: Folder): Folder => {
    for (const [k, c] of n.folders) n.folders.set(k, squash(c));
    if (n.path && n.files.length === 0 && n.folders.size === 1) {
      const only = [...n.folders.values()][0];
      return { ...only, name: `${n.name}/${only.name}` };
    }
    return n;
  };
  return squash(root);
}
/** Files in tree order (folders first, by name), for previous / next. */
function treeOrder(n: Folder): TreeFile[] {
  return [...[...n.folders.values()].sort((a, b) => a.name.localeCompare(b.name)).flatMap(treeOrder), ...[...n.files].sort((a, b) => a.path.localeCompare(b.path))];
}

export function ConflictsPage({ status, switchSession = null, paneWidth = 36 }: { status: RepoStatus | null; switchSession?: SwitchSession | null; paneWidth?: number }) {
  const { activeRepo, showError, bump, toast, setRepoTab } = useApp();
  const repoId = activeRepo!.id;
  const [overview, setOverview] = useState<ConflictOverview | null>(null);
  // Arriving straight from a merge, the status may not have caught up yet: wait briefly before "No conflicts".
  const [settled, setSettled] = useState(false);
  useEffect(() => {
    const t = window.setTimeout(() => setSettled(true), 2000);
    return () => window.clearTimeout(t);
  }, []);
  const [contents, setContents] = useState<Record<string, ConflictFile>>({});
  const [selected, setSelected] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);
  const [editor, setEditor] = useState<string | null>(null);
  const [confirmAbort, setConfirmAbort] = useState(false);
  const [continueOpen, setContinueOpen] = useState(false);
  const [finishOpen, setFinishOpen] = useState(false);
  const [undoOpen, setUndoOpen] = useState(false);
  const [menu, setMenu] = useState<'file' | 'op' | null>(null);
  const [collapsed, setCollapsed] = useState<Set<string>>(new Set());
  /** Blocks seen per file: a resolved file still counts its blocks in "x of y resolved". */
  const seenBlocks = useRef<Record<string, number>>({});

  const [choices, setChoicesState] = useState<Choices>(() => decisions.get(repoId) ?? {});
  const setChoices = (f: (c: Choices) => Choices) =>
    setChoicesState((c) => {
      const next = f(c);
      decisions.set(repoId, next);
      return next;
    });

  const conflicted = status?.conflicted ?? [];
  const op = status?.operation ?? null;
  const session = !op ? switchSession : null;
  const current = session ? session.to : (overview?.current ?? status?.branch ?? 'current');
  const incoming = session ? (session.from ?? 'your changes') : (overview?.incoming ?? 'incoming');

  const loadOverview = useCallback(async () => {
    try {
      setOverview(await call('conflict:overview', { repoId }));
    } catch {
      setOverview(null);
    }
  }, [repoId]);
  useEffect(() => {
    void loadOverview();
  }, [loadOverview, status]);

  const files: OverviewFile[] = overview?.files ?? conflicted.map((c) => ({ path: c.path, state: 'conflicted' as const, conflictCode: c.conflictCode ?? null, changed: false, hasMarkers: true, canUndo: false }));
  const openFiles = files.filter((f) => f.state === 'conflicted');
  const openKey = openFiles.map((f) => `${f.path}:${f.changed}:${f.hasMarkers}`).join('|');

  // Every conflicted file is read up front: the counts ("6 left", "0 of 9") span all files.
  const [reread, setReread] = useState(0);
  useEffect(() => {
    let live = true;
    void Promise.all(openFiles.map((f) => call('conflict:get', { repoId, path: f.path }).then((c) => [f.path, c] as const).catch(() => null))).then((all) => {
      if (!live) return;
      const next: Record<string, ConflictFile> = {};
      for (const e of all) if (e) next[e[0]] = e[1];
      setContents(next);
    });
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [repoId, openKey, reread]);

  const segsOf = useMemo(() => {
    const m: Record<string, ConflictSegment[]> = {};
    for (const [p, c] of Object.entries(contents)) m[p] = parseConflictMarkers(c.content).filter((s): s is ConflictSegment => s.type === 'conflict');
    return m;
  }, [contents]);
  /** Blocks to decide in a file; a file without markers (deleted on one side, binary) is one whole-file decision. */
  const blocksOf = (p: string) => {
    const c = contents[p];
    if (!c) return seenBlocks.current[p] ?? 1;
    const f = files.find((x) => x.path === p);
    if (!c.hasMarkers || c.binary) return f?.changed ? 0 : 1;
    return segsOf[p]?.length ?? 0;
  };
  for (const f of openFiles) if (contents[f.path]) seenBlocks.current[f.path] = Math.max(seenBlocks.current[f.path] ?? 0, blocksOf(f.path));
  const decidedIn = (p: string) => Object.keys(choices[p] ?? {}).filter((k) => Number(k) < blocksOf(p)).length;
  const fileDone = (p: string) => decidedIn(p) >= blocksOf(p);
  const total = files.reduce((n, f) => n + (f.state === 'resolved' ? (seenBlocks.current[f.path] ?? 1) : blocksOf(f.path)), 0);
  const done = files.reduce((n, f) => n + (f.state === 'resolved' ? (seenBlocks.current[f.path] ?? 1) : Math.min(decidedIn(f.path), blocksOf(f.path))), 0);
  const left = total - done;
  const loaded = openFiles.every((f) => contents[f.path]);

  // Tree: conflicted (red until every block is decided), resolved and cleanly merged files (green).
  const treeFiles: TreeFile[] = useMemo(() => {
    const seen = new Set<string>();
    const out: TreeFile[] = [];
    for (const f of files) {
      seen.add(f.path);
      out.push({ path: f.path, kind: f.state === 'resolved' ? 'resolved' : 'conflict' });
    }
    if (op || session) for (const s of status?.staged ?? []) if (!seen.has(s.path)) (seen.add(s.path), out.push({ path: s.path, kind: 'merged' }));
    return out;
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [overview, status]);
  const tree = useMemo(() => buildTree(treeFiles), [treeFiles]);
  const ordered = useMemo(() => treeOrder(tree), [tree]);
  const red = (f: TreeFile) => f.kind === 'conflict' && !fileDone(f.path);

  useEffect(() => {
    if (selected && ordered.some((f) => f.path === selected)) return;
    setSelected((ordered.find((f) => f.kind === 'conflict') ?? ordered[0])?.path ?? null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [ordered]);
  useEffect(() => setEditor(null), [selected]);

  const sel = ordered.find((f) => f.path === selected) ?? null;
  const selIdx = sel ? ordered.indexOf(sel) : -1;
  const selInfo = files.find((f) => f.path === selected) ?? null;
  const file = selected ? (contents[selected] ?? null) : null;

  const decide = (p: string, i: number, v: Pick3) => setChoices((c) => ({ ...c, [p]: { ...(c[p] ?? {}), [i]: v } }));
  const allOf = (p: string, v: Pick3) => Object.fromEntries(Array.from({ length: blocksOf(p) }, (_, i) => [i, v])) as Record<number, Pick3>;
  const decideFile = (p: string, v: Pick3) => setChoices((c) => ({ ...c, [p]: allOf(p, v) }));
  const decideAll = (v: 'ours' | 'theirs') =>
    setChoices((c) => {
      const next = { ...c };
      for (const f of openFiles) next[f.path] = allOf(f.path, v);
      return next;
    });
  const clearFile = (p: string) =>
    setChoices((c) => {
      const next = { ...c };
      delete next[p];
      return next;
    });

  const run = async (fn: () => Promise<unknown>, success?: string) => {
    setBusy(true);
    try {
      await fn();
      if (success) toast(success);
    } catch (err) {
      showError(err);
    } finally {
      setBusy(false);
      bump();
      setReread((n) => n + 1);
      await loadOverview();
    }
  };

  /** Writes every decision, marks the files resolved, then finishes the merge / rebase / switch. */
  const confirm = () =>
    run(async () => {
      for (const f of openFiles) {
        const c = contents[f.path];
        if (!c) continue;
        const ch = choices[f.path] ?? {};
        if (c.hasMarkers && !c.binary) {
          const map: Record<number, ConflictChoice> = {};
          for (const [k, v] of Object.entries(ch)) map[Number(k)] = v;
          await call('conflict:write', { repoId, path: f.path, content: resolveConflicts(c.content, map) });
        } else if (!f.changed && (ch[0] === 'ours' || ch[0] === 'theirs')) {
          await call('conflict:takeSide', { repoId, path: f.path, side: ch[0] });
        }
        await call('conflict:markResolved', { repoId, path: f.path });
      }
      decisions.delete(repoId);
      setChoicesState({});
      if (op) setContinueOpen(true);
      else if (session) setFinishOpen(true);
      else toast('All conflicts resolved');
    });

  const scroller = useRef<HTMLDivElement>(null);
  const [pendingJump, setPendingJump] = useState<number | null>(null);
  const jump = (i: number) => scroller.current?.querySelector(`[data-block="${i}"]`)?.scrollIntoView({ block: 'center', behavior: 'smooth' });
  useEffect(() => {
    if (pendingJump === null || !file) return;
    jump(pendingJump);
    setPendingJump(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pendingJump, file]);
  /** Next undecided block: in this file, else the first one in the next file that still has one. */
  const firstOpen = (p: string) => {
    for (let i = 0; i < blocksOf(p); i++) if (!choices[p]?.[i]) return i;
    return -1;
  };
  const nextUnresolved = () => {
    if (selected && sel?.kind === 'conflict') {
      const i = firstOpen(selected);
      if (i >= 0) return jump(i);
    }
    const start = Math.max(0, selIdx);
    for (let k = 1; k <= ordered.length; k++) {
      const f = ordered[(start + k) % ordered.length];
      if (red(f)) {
        setSelected(f.path);
        setPendingJump(Math.max(0, firstOpen(f.path)));
        return;
      }
    }
  };
  const step = (d: 1 | -1) => {
    if (ordered.length) setSelected(ordered[(selIdx + d + ordered.length) % ordered.length].path);
  };

  const empty = !op && conflicted.length === 0 && !session && files.length === 0;
  if (!status || (empty && !settled)) return <div className="content"><Spinner label="Opening conflicts…" /></div>;
  if (empty) {
    return (
      <div className="content">
        <div className="empty">
          ✓ No conflicts.{' '}
          <button className="btn sm" onClick={() => setRepoTab('changes')}>
            Back to changes
          </button>
        </div>
      </div>
    );
  }
  const opLabel = op ?? 'merge';
  const confirmLabel = session ? 'Confirm & finish' : op && op !== 'merge' ? `Confirm ${op}` : 'Confirm merge';

  // ---- Tree (right panel) ----
  const fileRow = (f: TreeFile, depth: number) => (
    <div
      key={f.path}
      className={`fx-file tn mc-file ${red(f) ? 'bad' : 'good'} ${selected === f.path ? 'on' : ''}`}
      style={{ paddingLeft: 10 + depth * 16 }}
      onClick={() => setSelected(f.path)}
      title={f.kind === 'merged' ? `${f.path} · merged cleanly` : red(f) ? `${f.path} · conflict` : `${f.path} · ${f.kind === 'resolved' ? 'resolved' : 'decided'}`}
    >
      <span className="mc-dot" />
      <span className="fx-name ellipsis grow">{f.path.split('/').pop()}</span>
      {f.kind === 'conflict' && <span className="mc-n">{red(f) ? blocksOf(f.path) - decidedIn(f.path) : <Svg d={IC.check} size={12} />}</span>}
    </div>
  );
  const toggleFolder = (p: string) =>
    setCollapsed((s) => {
      const x = new Set(s);
      if (x.has(p)) x.delete(p);
      else x.add(p);
      return x;
    });
  const folderRows = (n: Folder, depth: number): ReactNode[] => {
    const out: ReactNode[] = [];
    [...n.folders.values()]
      .sort((a, b) => a.name.localeCompare(b.name))
      .forEach((c) => {
        const closed = collapsed.has(c.path);
        out.push(
          <div key={`d:${c.path}`} className={`fx-folder ${depth ? 'tn' : ''}`} style={{ paddingLeft: 10 + depth * 16 }} onClick={() => toggleFolder(c.path)}>
            <span className={`rn-caret ${closed ? '' : 'open'}`} aria-hidden>
              ›
            </span>
            <span className="chg-folder">
              <Svg d={IC.folder} />
            </span>
            <span className="chg-dir-name">{c.name}</span>
          </div>,
        );
        if (!closed) out.push(...folderRows(c, depth + 1));
      });
    [...n.files].sort((a, b) => a.path.localeCompare(b.path)).forEach((f) => out.push(fileRow(f, depth)));
    return out;
  };

  const treePane = (
    // Same frame as the Changes panel beside History: the Changes / Staged slot holds the conflict count and file navigation.
    <aside className="rn-changes mc-pane" style={{ width: `${paneWidth}%` }}>
      <div className="content flush ws-dock-wrap">
        <div className="split cb-split ws-dock">
          <div className="left cb-left chg">
            <div className="chg-tabs mc-tabs">
              <button className="mc-count" onClick={nextUnresolved} disabled={!left} title={left ? 'Go to the next unresolved conflict' : 'Every conflict is decided'}>
                <Svg d={IC.left} />
                Conflicts <span className={`chg-tab-n ${left ? 'bad' : 'ok'}`}>{left}</span>
              </button>
              <div className="mc-step">
                <button onClick={() => step(-1)} disabled={ordered.length < 2} aria-label="Previous file" title="Previous file">
                  <Svg d={IC.up} />
                </button>
                <span>{ordered.length ? `${selIdx + 1} of ${ordered.length}` : '0 of 0'}</span>
                <button onClick={() => step(1)} disabled={ordered.length < 2} aria-label="Next file" title="Next file">
                  <Svg d={IC.down} />
                </button>
              </div>
            </div>

            <div className="chg-filter mc-route" title={`${incoming} → ${current}`}>
              <span className="mc-br in">{incoming}</span>
              <span className="mc-arrow">
                <Svg d={IC.right} size={12} />
              </span>
              <span className="mc-br">{current}</span>
              <span className="grow" />
            </div>

            <div className="mc-bulk">
              <button className="mc-accept in" disabled={busy || !openFiles.length || !loaded} onClick={() => decideAll('theirs')} title={`Use ${incoming} in every conflict`}>
                Accept Incoming
              </button>
              <button className="mc-accept cur" disabled={busy || !openFiles.length || !loaded} onClick={() => decideAll('ours')} title={`Keep ${current} in every conflict`}>
                Accept Current
              </button>
            </div>

            <div className="mc-tree">{folderRows(tree, 0)}</div>
          </div>
        </div>
      </div>
    </aside>
  );

  // ---- Resolver (main area) ----
  const dir = selected && selected.includes('/') ? selected.slice(0, selected.lastIndexOf('/') + 1) : '';
  const base = selected ? selected.slice(dir.length) : '';
  let body: ReactNode = null;
  let lineCount = 0;
  const note = (title: string, text: string, extra?: ReactNode) => (
    <div className="mc-note">
      <span className="mc-note-ic">
        <Svg d={IC.check} size={16} />
      </span>
      <div className="grow">
        <strong>{title}</strong>
        <div className="small muted">{text}</div>
      </div>
      {extra}
    </div>
  );
  if (sel && sel.kind !== 'conflict') {
    body =
      sel.kind === 'merged'
        ? note('Merged cleanly', 'Git merged this file on its own: nothing to decide.')
        : note(
            'Resolved',
            'Marked as resolved. Restore reopens the original conflict.',
            selInfo?.canUndo && (
              <button className="btn sm" disabled={busy} onClick={() => void run(() => call('conflict:undo', { repoId, path: sel.path }), 'Conflict reopened')}>
                Restore conflict
              </button>
            ),
          );
  } else if (sel && !file) {
    body = (
      <div className="mc-note">
        <Spinner label="Reading…" />
      </div>
    );
  } else if (file && editor !== null) {
    body = (
      <div className="mc-editor">
        <textarea className="code" value={editor} onChange={(e) => setEditor(e.target.value)} spellCheck={false} />
        <div className="row">
          <span className="small muted grow">Remove every &lt;&lt;&lt;&lt;&lt;&lt;&lt; ======= &gt;&gt;&gt;&gt;&gt;&gt;&gt; line, then save.</span>
          <button className="btn cancel sm" onClick={() => setEditor(null)}>
            Cancel
          </button>
          <button
            className="btn primary sm"
            disabled={busy}
            onClick={() =>
              void run(async () => {
                await call('conflict:write', { repoId, path: file.path, content: editor });
                clearFile(file.path);
                setEditor(null);
              }, 'Saved')
            }
          >
            Save
          </button>
        </div>
      </div>
    );
  } else if (file && (!file.hasMarkers || file.binary)) {
    body = selInfo?.changed
      ? note('Edited', 'No conflict markers left: it is marked resolved on confirm.')
      : (
          <div className="mc-code-wrap">
            <div className="mc-code" ref={scroller}>
              <div className={`mc-bh ${choices[file.path]?.[0] ? 'done' : ''}`} data-block={0}>
                <strong>Whole file</strong>
                <span className="mc-l">{file.explanation}</span>
                <span className="grow" />
                <Seg value={choices[file.path]?.[0]} onPick={(x) => decide(file.path, 0, x)} both={false} />
              </div>
            </div>
          </div>
        );
  } else if (file) {
    // Lines are numbered as in the result with "current" kept; incoming lines carry no number.
    let n = 0;
    const rows: ReactNode[] = [];
    const marks: { at: number; i: number; done: boolean }[] = [];
    for (const seg of parseConflictMarkers(file.content)) {
      if (seg.type === 'common') {
        for (const l of splitLines(seg.text)) {
          n++;
          rows.push(
            <div key={`c${n}`} className="mc-ln">
              <span className="mc-no">{n}</span>
              <span className="mc-tag" />
              <code>{l || ' '}</code>
            </div>,
          );
        }
        continue;
      }
      const v = choices[file.path]?.[seg.index];
      const ours = splitLines(seg.ours);
      const theirs = splitLines(seg.theirs);
      const from = n + 1;
      marks.push({ at: rows.length, i: seg.index, done: !!v });
      rows.push(
        <div key={`h${seg.index}`} className={`mc-bh ${v ? 'done' : ''}`} data-block={seg.index}>
          <strong>Conflict {seg.index + 1}</strong>
          <span className="mc-l">{ours.length > 1 ? `L${from}–${from + ours.length - 1}` : `L${from}`}</span>
          <span className={v ? 'mc-ok' : 'mc-warn'}>· {v ? (v === 'ours' ? 'Current' : v === 'theirs' ? 'Incoming' : 'Both') : 'Unresolved'}</span>
          <span className="grow" />
          <Seg value={v} onPick={(x) => decide(file.path, seg.index, x)} />
        </div>,
      );
      if (!ours.length)
        rows.push(
          <div key={`o${seg.index}-e`} className={`mc-ln cur ${v === 'theirs' ? 'off' : ''}`}>
            <span className="mc-no" />
            <span className="mc-tag">current</span>
            <code className="muted">(nothing)</code>
          </div>,
        );
      ours.forEach((l, k) => {
        n++;
        rows.push(
          <div key={`o${seg.index}-${k}`} className={`mc-ln cur ${v === 'theirs' ? 'off' : ''}`}>
            <span className="mc-no">{n}</span>
            <span className="mc-tag">{k === 0 ? 'current' : ''}</span>
            <code>{l || ' '}</code>
          </div>,
        );
      });
      if (!theirs.length)
        rows.push(
          <div key={`t${seg.index}-e`} className={`mc-ln inc ${v === 'ours' ? 'off' : ''}`}>
            <span className="mc-no" />
            <span className="mc-tag">incoming</span>
            <code className="muted">(nothing)</code>
          </div>,
        );
      theirs.forEach((l, k) =>
        rows.push(
          <div key={`t${seg.index}-${k}`} className={`mc-ln inc ${v === 'ours' ? 'off' : ''}`}>
            <span className="mc-no" />
            <span className="mc-tag">{k === 0 ? 'incoming' : ''}</span>
            <code>{l || ' '}</code>
          </div>,
        ),
      );
    }
    lineCount = n;
    const totalRows = rows.length || 1;
    body = (
      <div className="mc-code-wrap">
        <div className="mc-code" ref={scroller}>
          {rows}
        </div>
        <div className="mc-map" aria-hidden>
          {marks.map((m) => (
            <button key={m.i} className={`mc-mark ${m.done ? 'done' : ''}`} style={{ top: `${(m.at / totalRows) * 100}%` }} onClick={() => jump(m.i)} title={`Conflict ${m.i + 1}`} tabIndex={-1} />
          ))}
        </div>
      </div>
    );
  }

  const blocksHere = selected && sel?.kind === 'conflict' ? blocksOf(selected) : 0;
  const unresolvedHere = sel?.kind === 'conflict' && !!selected && !fileDone(selected);
  const showChips = !!file?.hasMarkers && !file.binary && editor === null && sel?.kind === 'conflict';
  const resolver = (
    <div className="rn-page mc-page">
      {sel ? (
        <>
          <div className="history-toolbar ws-toolbar mc-top">
            <span className="mc-path" title={selected ?? ''}>
              <span className="mc-dir"><bdi>{dir}</bdi></span>
              <strong>{base}</strong>
            </span>
            {sel.kind === 'conflict' ? <span className={`mc-pill ${unresolvedHere ? 'warn' : 'ok'}`}>{unresolvedHere ? 'Unresolved' : 'Resolved'}</span> : <span className="mc-pill ok">{sel.kind === 'merged' ? 'Merged' : 'Resolved'}</span>}
            {showChips && (
              <span className="mc-chips">
                {Array.from({ length: blocksHere }, (_, i) => (
                  <button key={i} className={`mc-chip ${choices[selected!]?.[i] ? 'done' : ''}`} onClick={() => jump(i)} title={`Conflict ${i + 1}`}>
                    {i + 1}
                  </button>
                ))}
              </span>
            )}
            <span className="grow" />
            <button className="mc-next" disabled={!left} onClick={nextUnresolved}>
              Next unresolved <span className="mc-next-n">{left} left</span>
              <span className="mc-next-go">
                <Svg d={IC.right} size={13} />
              </span>
            </button>
            {file && sel.kind === 'conflict' && (
              <span className="mc-menu-host">
                <button className="mc-ib" onClick={() => setMenu(menu === 'file' ? null : 'file')} aria-label="File actions">
                  <Svg d={IC.more} />
                </button>
                {menu === 'file' && (
                  <div className="mc-menu">
                    <button onClick={() => (setMenu(null), decideFile(file.path, 'ours'))}>Current for this file</button>
                    <button onClick={() => (setMenu(null), decideFile(file.path, 'theirs'))}>Incoming for this file</button>
                    {file.hasMarkers && !file.binary && <button onClick={() => (setMenu(null), decideFile(file.path, 'both'))}>Both for this file</button>}
                    {decidedIn(file.path) > 0 && <button onClick={() => (setMenu(null), clearFile(file.path))}>Clear my choices</button>}
                    {!file.binary && <button onClick={() => (setMenu(null), setEditor(file.content))}>Edit manually</button>}
                    {selInfo?.canUndo && (
                      <button
                        onClick={() => {
                          setMenu(null);
                          void run(async () => {
                            await call('conflict:undo', { repoId, path: file.path });
                            clearFile(file.path);
                          }, 'Original conflict restored');
                        }}
                      >
                        Restore original
                      </button>
                    )}
                  </div>
                )}
              </span>
            )}
          </div>
          {showChips && (
            <div className="mc-legend">
              <span className="mc-key cur">Current</span>
              <span className="mc-key inc">Incoming</span>
              <span className="grow" />
              <span>Click a mark to jump</span>
              <span>{lineCount} lines</span>
            </div>
          )}
          {body}
        </>
      ) : (
        <div className="mc-note">Nothing to show.</div>
      )}
      <div className="mc-foot">
        {op ? (
          <button className="mc-abort" disabled={busy} onClick={() => setConfirmAbort(true)}>
            Abort {opLabel}
          </button>
        ) : session ? (
          <button className="mc-abort" disabled={busy || !session.stashExists} onClick={() => setUndoOpen(true)}>
            Undo switch
          </button>
        ) : null}
        <span className="grow" />
        <span className="mc-foot-n">
          {done} of {total} conflict{total === 1 ? '' : 's'} resolved
        </span>
        <button className="mc-confirm" disabled={busy || left > 0 || !loaded} onClick={() => void confirm()}>
          <Svg d={IC.check} /> {busy ? 'Working…' : confirmLabel}
        </button>
      </div>
    </div>
  );

  return (
    <div className="rn-split mc" onClick={(e) => menu && !(e.target as HTMLElement).closest('.mc-menu-host') && setMenu(null)}>
      {resolver}
      {treePane}

      {confirmAbort && (
        <ConfirmDialog
          title={`Abort ${opLabel}`}
          explanation={<>Stops the {opLabel} and restores your branch and files to exactly how they were before it started.</>}
          impact={<>Any conflict resolutions you made during this {opLabel} are discarded. Commits that existed before are not affected.</>}
          affected={conflicted.map((c) => c.path)}
          confirmLabel={`Abort ${opLabel}`}
          danger
          onCancel={() => setConfirmAbort(false)}
          onConfirm={async () => {
            try {
              await call('conflict:abort', { repoId, confirmed: true });
              decisions.delete(repoId);
              toast(`${opLabel} aborted — repository restored`, 'info');
              setRepoTab('changes');
            } catch (err) {
              showError(err);
            }
            setConfirmAbort(false);
            bump();
          }}
        />
      )}
      {finishOpen && session && <FinishSwitchDialog repoId={repoId} session={session} onClose={() => setFinishOpen(false)} />}
      {undoOpen && session && <UndoSwitchDialog repoId={repoId} session={session} onClose={() => setUndoOpen(false)} />}
      {continueOpen && (
        <CommitDialog
          repoId={repoId}
          mode="continue"
          onClose={() => setContinueOpen(false)}
          onDone={() => {
            setContinueOpen(false);
            toast(`${opLabel} completed`);
            bump();
            setRepoTab('changes');
          }}
        />
      )}
    </div>
  );
}

/** Current | Incoming | Both, for one block. */
function Seg({ value, onPick, both = true }: { value?: Pick3; onPick: (v: Pick3) => void; both?: boolean }) {
  const opts: [Pick3, string][] = [
    ['ours', 'Current'],
    ['theirs', 'Incoming'],
  ];
  if (both) opts.push(['both', 'Both']);
  return (
    <span className="mc-seg" role="radiogroup">
      {opts.map(([v, l]) => (
        <button key={v} role="radio" aria-checked={value === v} className={value === v ? `on ${v}` : ''} onClick={() => onPick(v)}>
          {l}
        </button>
      ))}
    </span>
  );
}

function FinishSwitchDialog({ repoId, session, onClose }: { repoId: string; session: SwitchSession; onClose: () => void }) {
  const { showError, toast, bump, setRepoTab } = useApp();
  const [dropBackup, setDropBackup] = useState(true);
  const [busy, setBusy] = useState(false);
  const finish = async () => {
    setBusy(true);
    try {
      const r = await call('git:switchFinish', { repoId, dropBackup });
      toast(`Done — your changes are now uncommitted changes on ${session.to}${r.droppedBackup ? '' : ' (backup stash kept)'}`);
      onClose();
      bump();
      setRepoTab('changes');
    } catch (err) {
      showError(err);
      setBusy(false);
    }
  };
  return (
    <Modal
      title="Finish Bringing Your Changes"
      size="narrow"
      onClose={onClose}
      locked={busy}
      footer={
        <>
          <button className="btn cancel" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <button className="btn primary" onClick={finish} disabled={busy}>
            {busy ? 'Finishing…' : 'Finish'}
          </button>
        </>
      }
    >
      <p>
        Your resolved files stay on <strong>{session.to}</strong> as ordinary uncommitted changes (nothing is committed). Review them in the Changes tab and commit when ready.
      </p>
      <label className="check">
        <input type="checkbox" checked={dropBackup} onChange={(e) => setDropBackup(e.target.checked)} /> Delete the backup stash of the original changes
      </label>
      {!dropBackup && <p className="small muted">The backup stays in Branches & Stash until you drop it.</p>}
    </Modal>
  );
}

function UndoSwitchDialog({ repoId, session, onClose }: { repoId: string; session: SwitchSession; onClose: () => void }) {
  const { showError, toast, bump, setRepoTab } = useApp();
  const [returnToSource, setReturnToSource] = useState(!!session.from);
  const [busy, setBusy] = useState(false);
  const undo = async () => {
    setBusy(true);
    try {
      const r = await call('git:switchUndo', { repoId, returnToSource, confirmed: true });
      toast(r.message, r.restored ? 'success' : 'warning');
      onClose();
      bump();
      setRepoTab(r.restored ? 'changes' : 'conflicts');
    } catch (err) {
      showError(err);
      setBusy(false);
    }
  };
  return (
    <Modal
      title="Undo Bringing Your Changes"
      icon="↩"
      onClose={onClose}
      locked={busy}
      footer={
        <>
          <button className="btn cancel" onClick={onClose} disabled={busy}>
            Cancel
          </button>
          <button className="btn primary" onClick={undo} disabled={busy}>
            {busy ? 'Undoing…' : 'Undo'}
          </button>
        </>
      }
    >
      <p>
        The partly merged files on <strong>{session.to}</strong> are discarded — including any resolutions you made here. Your <strong>original changes are safe</strong> in the backup stash.
      </p>
      {session.from && (
        <label className={`radio-card ${returnToSource ? 'selected' : ''}`}>
          <input type="radio" checked={returnToSource} onChange={() => setReturnToSource(true)} />
          <div>
            <strong>Go back to {session.from} with my changes</strong>
            <div className="small muted">Switches back and restores your changes exactly as they were before the switch.</div>
          </div>
        </label>
      )}
      <label className={`radio-card ${!returnToSource ? 'selected' : ''}`}>
        <input type="radio" checked={!returnToSource} onChange={() => setReturnToSource(false)} />
        <div>
          <strong>Stay on {session.to} with a clean working tree</strong>
          <div className="small muted">Your changes remain in the stash; apply or pop them later from Branches & Stash.</div>
        </div>
      </label>
    </Modal>
  );
}
