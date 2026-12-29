import { memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import type { BlameInfo, FileAtCommit } from '../../../shared/types';
import { loadBlame, whenText } from '../../components/DiffViewer';
import { authorColor } from '../history/graphStyle';
import { Markdown } from '../../components/Markdown';
import { BinaryView, ImageStage, imageMime, isViewablePath } from './BinaryView';
import { call } from '../../services/api';
import { langFor, tokenize, type Tok } from './syntax';
import { Fragment } from 'react';
import { useTopLayer } from '../../components/ui/useTopLayer';
import { Segmented } from '../../components/ui/Segmented';
import { Menu, MenuItem, MenuSep } from '../../components/ui/Menu';
import { EmptyState } from '../../components/ui/EmptyState';
import { Avatar } from '../../components/ui/Avatar';
import { Icon } from '../../components/ui/Icon';
import { MiddleText } from '../../components/ui/MiddleText';
import { onClipboard, readClipboard, writeClipboard } from '../../services/clipboard';
import { useApp } from '../../state/AppState';
import { EditMenu } from './EditMenu';
import { FindBar } from './FindBar';
import { offsetOf, shownOf, spotsIn, type EditKey, type EditStart } from './textSpots';
import { useFind } from './useFind';

export const isMarkdown = (p: string) => /\.(md|markdown|mdx)$/i.test(p);

/**
 * An image a Markdown file refers to, as a data: URL the window may show. Relative paths are read from the same
 * branch or commit as the document (or the working copy); "/x.png" is the repository root; web images (https)
 * are fetched by the main process. GitHub "blob" links to an image in this repository are not rewritten.
 */
export async function resolveMdImage(src: string, docPath: string, source: { repoId: string; ref: string | null }): Promise<string | null> {
  const addr = src.trim();
  if (!addr) return null;
  if (/^data:image\//i.test(addr)) return addr;
  if (/^https:\/\//i.test(addr)) {
    const r = await call('code:remoteImage', { url: addr }).catch(() => null);
    return r ? `data:${r.mime};base64,${r.base64}` : null;
  }
  if (/^[a-z][a-z0-9+.-]*:/i.test(addr) || addr.startsWith('//')) return null; // http:, file:, mailto:, … not loaded
  let rel: string;
  try {
    rel = decodeURIComponent(addr.split(/[?#]/)[0]);
  } catch {
    rel = addr.split(/[?#]/)[0];
  }
  const parts = rel.startsWith('/') ? [] : docPath.split('/').slice(0, -1);
  for (const seg of rel.replace(/^\/+/, '').split('/')) {
    if (!seg || seg === '.') continue;
    if (seg === '..') {
      if (!parts.length) return null; // outside the repository
      parts.pop();
    } else parts.push(seg);
  }
  const path = parts.join('/');
  const mime = imageMime(path);
  if (!mime) return null;
  const b = await call('code:bytes', { repoId: source.repoId, ref: source.ref, path }).catch(() => null);
  return b && !b.tooLarge && b.base64 ? `data:${mime};base64,${b.base64}` : null;
}

export function formatBytes(n: number | null | undefined): string {
  if (n === null || n === undefined) return '';
  if (n < 1024) return `${n} B`;
  if (n < 1024 * 1024) return `${(n / 1024).toFixed(1)} KB`;
  return `${(n / 1024 / 1024).toFixed(1)} MB`;
}

function highlight(line: string, term: string): ReactNode {
  if (!term) return line || ' ';
  const lower = line.toLowerCase();
  const out: ReactNode[] = [];
  let at = 0;
  for (let i = lower.indexOf(term); i !== -1; i = lower.indexOf(term, at)) {
    out.push(line.slice(at, i), <mark key={i}>{line.slice(i, i + term.length)}</mark>);
    at = i + term.length;
  }
  out.push(line.slice(at));
  return out;
}

/** Indent unit of a file (2, 4 or tab), from its indented lines. */
export function indentUnit(lines: string[]): number {
  const counts = new Map<number, number>();
  let prev = 0;
  for (const l of lines.slice(0, 2000)) {
    if (!l.trim()) continue;
    const w = /^[ ]*/.exec(l)![0].length;
    const d = Math.abs(w - prev);
    if (d === 2 || d === 4 || d === 8) counts.set(d, (counts.get(d) ?? 0) + 1);
    prev = w;
  }
  if (lines.some((l) => l.startsWith('\t'))) return 4;
  return [...counts.entries()].sort((a, b) => b[1] - a[1])[0]?.[0] ?? 4;
}

interface RowProps {
  /** Its number, from 1. */
  n: number;
  line: string;
  toks?: Tok[];
  unit: number;
  /** Marked in the text. */
  term: string;
  active: boolean;
  hit: boolean;
  /** Of who changed it last. */
  color?: string;
  /** Who changed it, when and why; shown behind the caret line. */
  lens?: string;
  onPick: (n: number, toggle: boolean) => void;
}

/** One line of the file. It is drawn again only when it changed: a large file has many. */
const Row = memo(function Row({ n, line, toks, unit, term, active, hit, color, lens, onPick }: RowProps) {
  const lead = /^[ \t]*/.exec(line)![0];
  const width = lead.replace(/\t/g, ' '.repeat(unit)).length;
  const levels = line.trim() ? Math.floor(width / unit) : 0;
  const lineToks = toks ?? [{ k: 'plain' as const, t: line }];
  // Leading whitespace is drawn as indent guides; the tokens carry the rest.
  let skip = lead.length;
  const parts: ReactNode[] = [];
  lineToks.forEach((tk, n) => {
    let text = tk.t;
    if (skip > 0) {
      const cut = Math.min(skip, text.length);
      text = text.slice(cut);
      skip -= cut;
    }
    if (!text) return;
    parts.push(
      <span key={n} className={`tk-${tk.k}`}>
        {highlight(text, term)}
      </span>,
    );
  });
  return (
    <tr data-ln={n} className={active ? 'active' : hit ? 'hit' : undefined} onClick={() => onPick(n, false)}>
      <td
        className="ln"
        style={color ? { ['--bl' as string]: color } : undefined}
        data-b={color ? '' : undefined}
        onClick={(e) => {
          e.stopPropagation();
          onPick(n, true);
        }}
      >
        {n}
      </td>
      <td className="lc">
        {levels > 0 && (
          <span className="cv-indent">
            {Array.from({ length: levels }, (_, k) => (
              <span key={k} className="cv-guide">
                {' '.repeat(unit)}
              </span>
            ))}
            {' '.repeat(Math.max(0, width - levels * unit))}
          </span>
        )}
        {levels === 0 && lead && <span>{lead.replace(/\t/g, ' '.repeat(unit))}</span>}
        {parts.length ? parts : !lead ? ' ' : null}
        {lens && (
          <span className="cv-lens" aria-hidden>
            {lens}
          </span>
        )}
      </td>
    </tr>
  );
});

/**
 * File view, IDE style (like JetBrains Rider): a file tab, syntax colours, a sticky line-number gutter, indent
 * guides, the caret line, search marks on the scrollbar and a status bar. It scrolls on its own, inside the page.
 * Markdown files can be previewed. It is for reading and finding; with `onEdit`, typing, pasting or replacing in it starts the editor.
 */
export function FileView({ file, line, term, onLink, toolbar, menu, blame, source, onEdit }: { file: FileAtCommit; line: number | null; term: string; onLink: (href: string) => void; toolbar: ReactNode; /** Extra entries for the "⋯" menu. */ menu?: FileMenuItem[]; /** Where to read line history from; hover a line to see who changed it and when. */ blame?: { repoId: string; rev: string }; /** Where to load the bytes of images, PDFs and other binary files from (ref null: working copy). */ source?: { repoId: string; ref: string | null }; /** The file can be changed: called with the place and the keys once something is typed, pasted or cut. */ onEdit?: (start: EditStart) => void }) {
  const { showError } = useApp();
  const svg = /\.svg$/i.test(file.path);
  const md = isMarkdown(file.path) || svg;
  // Images, PDFs and other binary files open in a viewer instead of as text.
  const viewer = (file.binary || isViewablePath(file.path)) && !!source;
  const [mode, setMode] = useState<'preview' | 'code'>(md ? 'preview' : 'code');
  const [active, setActive] = useState<number | null>(line);
  const [wrap, setWrap] = useState(false);
  const body = useRef<HTMLDivElement>(null);
  const panel = useRef<HTMLDivElement>(null);
  const lines = useMemo(() => {
    const l = file.content.replace(/\r\n/g, '\n').split('\n');
    if (l.length > 1 && l[l.length - 1] === '') l.pop();
    return l;
  }, [file.content]);
  const lang = useMemo(() => langFor(file.path), [file.path]);
  const toks = useMemo(() => (file.binary ? [] : tokenize(lines, lang.key)), [lines, lang.key, file.binary]);
  const unit = useMemo(() => indentUnit(lines), [lines]);
  const crlf = file.content.includes('\r\n');

  // ---- line history (git blame): a strip per author, a card on hover, the caret line's author inline ----
  const [bl, setBl] = useState<BlameInfo | null>(null);
  const [hover, setHover] = useState<{ x: number; y: number; n: number } | null>(null);
  const hoverTimer = useRef<number | undefined>(undefined);
  const card = useRef<HTMLDivElement>(null);
  useEffect(() => {
    setBl(null);
    setHover(null);
    if (!blame || file.binary || viewer) return;
    let live = true;
    void loadBlame(blame.repoId, blame.rev, file.path).then((b) => live && setBl(b));
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [blame?.repoId, blame?.rev, file.path, file.hash, file.binary]);
  useLayoutEffect(() => {
    const el = card.current;
    if (!el || !hover) return;
    const w = el.offsetWidth;
    const h = el.offsetHeight;
    el.style.left = `${Math.max(8, Math.min(hover.x + 14, window.innerWidth - w - 8))}px`;
    el.style.top = `${hover.y + 18 + h > window.innerHeight - 8 ? Math.max(8, hover.y - h - 12) : hover.y + 18}px`;
  }, [hover]);
  const commitAt = (n: number) => {
    const h = bl?.lines[n - 1];
    return h ? { hash: h, c: bl!.commits[h] } : null;
  };
  const onMove = (e: React.MouseEvent) => {
    const tr = (e.target as HTMLElement).closest('tr');
    const n = Number(tr?.dataset.ln);
    window.clearTimeout(hoverTimer.current);
    if (!n || !commitAt(n)) {
      hoverTimer.current = window.setTimeout(() => setHover(null), 80);
      return;
    }
    const { clientX: x, clientY: y } = e;
    const same = hover && commitAt(hover.n)?.hash === commitAt(n)?.hash;
    if (same) {
      setHover({ x, y, n });
      return;
    }
    hoverTimer.current = window.setTimeout(() => setHover({ x, y, n }), hover ? 0 : 260);
  };
  const hv = hover ? commitAt(hover.n) : null;
  const hvCount = hv && bl ? bl.lines.filter((x) => x === hv.hash).length : 0;

  useEffect(() => {
    setMode(md && !line ? 'preview' : 'code');
    setActive(line);
    find.cursor(lineSpot(line ?? 1), lineSpot(line ?? 1));
  }, [file.path, file.hash, line, md]);

  useEffect(() => {
    if (mode !== 'code') return;
    if (!active) body.current?.scrollTo({ top: 0 });
    else body.current?.querySelector(`[data-ln="${active}"]`)?.scrollIntoView({ block: 'center' });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [mode, file.path]);
  useEffect(() => {
    if (mode === 'code' && active) body.current?.querySelector(`[data-ln="${active}"]`)?.scrollIntoView({ block: 'nearest' });
  }, [active, mode]);

  const inCode = mode === 'code' && !file.binary && !viewer;
  const lineSpot = (n: number) => offsetOf(lines, { line: n, col: 0 });
  const find = useFind({
    lines,
    drawn: inCode ? toks : null,
    panel,
    scroller: body,
    picked: () => {
      const { from, to } = body.current ? spots() : { from: { line: 1, col: 0 }, to: { line: 1, col: 0 } };
      return { start: offsetOf(lines, from), end: offsetOf(lines, to) };
    },
    show: (m) => setActive(lines.join('\n').slice(0, m.start).split('\n').length),
    row: (line) => body.current?.querySelector('tbody')?.rows[line]?.querySelector('.lc'),
    shown: (l, col) => shownOf(l, col, unit),
    onClosed: (at) => {
      body.current?.focus({ preventScroll: true });
      if (!at) return;
      const sel = window.getSelection();
      sel?.removeAllRanges();
      sel?.addRange(at);
    },
    // Also from a preview: it looks in the file's own text.
    onOpen: () => setMode('code'),
    canReplace: !!onEdit,
    off: file.binary || viewer,
  });
  /** The first replacement starts the editor, which goes on from the same place. */
  const replace = (run: 'one' | 'all') => () => {
    const m = find.matches[find.at];
    if (!m && run === 'one') return find.step(1);
    const spot = (pos: number) => {
      const before = lines.join('\n').slice(0, pos).split('\n');
      return { line: before.length, col: before.at(-1)!.length };
    };
    onEdit?.({ ...(m ? { from: spot(m.start), to: spot(m.end) } : spots()), keys: [], top: body.current?.scrollTop ?? 0, find: { state: find.state, run } });
  };

  const t = find.open ? '' : term.trim().toLowerCase();
  const hits = useMemo(() => (t ? lines.map((l, i) => (l.toLowerCase().includes(t) ? i + 1 : 0)).filter(Boolean) : []), [lines, t]);
  // Over the whole height, but no more than fit: a common word is on thousands of lines.
  const marked = find.open ? find.lines : hits;
  const marks = useMemo(() => [...new Map(marked.map((n) => [Math.floor((n * 400) / lines.length), n])).values()], [marked, lines]);
  const name = file.path.split('/').pop()!;

  const [editMenu, setEditMenu] = useState<{ x: number; y: number } | null>(null);
  /** The selection in the code, or the start of the caret line once the arrow keys moved it. */
  const spots = () => {
    const s = spotsIn(body.current!, lines, unit);
    const moved = { line: active ?? 1, col: 0 };
    return s && (s.from.line !== s.to.line || s.from.col !== s.to.col || s.from.line === active) ? s : { from: moved, to: moved };
  };
  /** The file's own text, with its tabs: the view draws those as spaces. */
  const picked = () => {
    const { from, to } = spots();
    return lines.join('\n').slice(offsetOf(lines, from), offsetOf(lines, to));
  };
  const edit = (key: EditKey, at = spots()) => onEdit?.({ ...at, keys: [key], top: body.current?.scrollTop ?? 0 });
  const paste = () => {
    const at = spots();
    void readClipboard().then((text) => text && edit({ k: 'insert', text }, at), showError);
  };
  const cut = () => {
    const at = spots();
    void writeClipboard(picked()).then(() => edit({ k: 'delete' }, at), showError);
  };
  const selectAll = () => window.getSelection()?.selectAllChildren(body.current!.querySelector('tbody')!);

  /** Moves the caret line; the next search goes on from there. */
  const goTo = (n: number) => {
    setActive(n);
    find.cursor(lineSpot(n), lineSpot(n));
  };
  const onKey = (e: React.KeyboardEvent) => {
    const ctrl = (e.ctrlKey || e.metaKey) && !e.altKey;
    const key = e.key.toLowerCase();
    const typed: EditKey | null = ctrl || (e.altKey && !e.ctrlKey) ? null : e.key.length === 1 ? { k: 'insert', text: e.key } : e.key === 'Enter' ? { k: 'insert', text: '\n' } : e.key === 'Backspace' ? { k: 'back' } : e.key === 'Delete' ? { k: 'delete' } : null;
    const run = ctrl && key === 'a' ? selectAll : !onEdit ? null : ctrl && key === 'v' ? paste : ctrl && key === 'x' && picked() ? cut : typed ? () => edit(typed) : null;
    if (run) {
      // The page's own keys, such as "t" for the search, stay out of it.
      e.preventDefault();
      e.stopPropagation();
      return run();
    }
    // Arrow keys move the caret line while the code has focus.
    if (e.key !== 'ArrowDown' && e.key !== 'ArrowUp' && e.key !== 'PageDown' && e.key !== 'PageUp' && e.key !== 'Home' && e.key !== 'End') return;
    if (!e.ctrlKey && (e.key === 'Home' || e.key === 'End')) return;
    e.preventDefault();
    const page = Math.max(1, Math.floor((body.current?.clientHeight ?? 400) / 20) - 2);
    const cur = active ?? 0;
    const next = e.key === 'ArrowDown' ? cur + 1 : e.key === 'ArrowUp' ? cur - 1 : e.key === 'PageDown' ? cur + page : e.key === 'PageUp' ? cur - page : e.key === 'Home' ? 1 : lines.length;
    goTo(Math.max(1, Math.min(lines.length, next)));
  };

  const goToNow = useRef(goTo);
  goToNow.current = goTo;
  const pickLine = useCallback((n: number, toggle: boolean) => (toggle ? setActive((a) => (a === n ? null : n)) : goToNow.current(n)), []);
  const rows = useMemo(
    () =>
      lines.map((l, i) => {
        const n = i + 1;
        const by = commitAt(n)?.c;
        const on = active === n;
        return (
          <Row
            key={i}
            n={n}
            line={l}
            toks={toks[i]}
            unit={unit}
            term={t}
            active={on}
            hit={!!t && l.toLowerCase().includes(t)}
            color={by && authorColor(by.email || by.author)}
            lens={on && by ? `${by.author}, ${by.date ? whenText(by.date).split(' · ')[0] : ''} · ${by.summary}` : undefined}
            onPick={pickLine}
          />
        );
      }),
    // eslint-disable-next-line react-hooks/exhaustive-deps
    [lines, toks, unit, active, t, bl],
  );

  return (
    <div className={`file-panel cv fade-in ${inCode ? 'is-code' : ''} ${viewer || (svg && mode === 'preview') ? 'is-viewer' : ''}`} ref={panel}>
      <div className="cv-tabs">
        <span className="cv-tab" title={file.path}>
          <span className={`cv-dot lang-${lang.key}`} aria-hidden />
          <MiddleText text={name} />
        </span>
        {md && !viewer && (
          <Segmented
            size="sm"
            className="cv-mode"
            label="Show as"
            value={mode}
            onChange={(m) => {
              find.hide();
              setMode(m);
            }}
            options={[
              { value: 'preview', label: 'Preview' },
              { value: 'code', label: 'Code' },
            ]}
          />
        )}
        <span className="spacer" />
        <div className="cv-actions">
          {toolbar}
          <MoreMenu
            items={[
              inCode && { icon: <Icon name="wrap" />, label: 'Wrap lines', checked: wrap, run: () => setWrap((w) => !w) },
              ...(menu ?? []),
            ]}
          />
        </div>
      </div>
      {inCode && find.open && <FindBar {...find.bar} replace={onEdit && { one: replace('one'), all: replace('all') }} />}
      {viewer ? (
        <BinaryView repoId={source!.repoId} gitRef={source!.ref} path={file.path} />
      ) : file.binary ? (
        <EmptyState>This is a binary file and cannot be displayed.</EmptyState>
      ) : mode === 'preview' && svg ? (
        <ImageStage src={`data:image/svg+xml;charset=utf-8,${encodeURIComponent(file.content)}`} size={new Blob([file.content]).size} name={file.path} />
      ) : mode === 'preview' ? (
        <div className="file-panel-md cv-scroll">
          <Markdown source={file.content} onLink={onLink} image={source ? (src) => resolveMdImage(src, file.path, source) : undefined} />
        </div>
      ) : (
        <div className="cv-frame">
          <div
            className={`code-lines cv-scroll ${wrap ? 'wrap' : ''} ${bl ? 'blamed' : ''}`}
            ref={body}
            tabIndex={0}
            onKeyDown={onKey}
            onCopy={(e) => {
              const text = picked();
              if (!text) return;
              e.preventDefault();
              e.clipboardData.setData('text/plain', onClipboard(text));
            }}
            onContextMenu={(e) => {
              e.preventDefault();
              setHover(null);
              setEditMenu({ x: e.clientX, y: e.clientY });
            }}
            onMouseMove={bl ? onMove : undefined}
            onMouseLeave={() => {
              window.clearTimeout(hoverTimer.current);
              setHover(null);
            }}
            onScroll={() => hover && setHover(null)}
          >
            <table>
              <tbody>
                {rows}
              </tbody>
            </table>
          </div>
          {/* Marker stripe: search hits and the caret line, like an IDE's scrollbar marks. */}
          <div className="cv-stripe" aria-hidden>
            {marks.map((n) => (
              <i key={n} className="hit" style={{ top: `${((n - 1) / Math.max(1, lines.length)) * 100}%` }} onClick={() => goTo(n)} />
            ))}
            {active && <i className="caret" style={{ top: `${((active - 1) / Math.max(1, lines.length)) * 100}%` }} />}
          </div>
        </div>
      )}
      {hover &&
        hv &&
        createPortal(
          <div ref={card} className="bl-card" role="tooltip" style={{ ['--bl' as string]: authorColor(hv.c.email || hv.c.author) }}>
            <div className="bl-card-head">
              <Avatar name={hv.c.author} size={28} />
              <div className="grow" style={{ minWidth: 0 }}>
                <div className="bl-author">
                  <span className="ellipsis">{hv.c.author}</span>
                </div>
                <div className="bl-when" title={hv.c.date ? new Date(hv.c.date).toLocaleString() : ''}>
                  {hv.c.date ? whenText(hv.c.date) : 'date unknown'}
                </div>
              </div>
            </div>
            <div className="bl-summary">{hv.c.summary || '(no message)'}</div>
            <div className="bl-foot">
              <span className="mono">{hv.hash.slice(0, 7)}</span>
              <span>
                {hvCount} line{hvCount === 1 ? '' : 's'} in this file
              </span>
            </div>
          </div>,
          document.body,
        )}
      {editMenu && (
        <EditMenu
          at={editMenu}
          readOnly={!onEdit}
          onClose={() => setEditMenu(null)}
          actions={{ cut: picked() ? cut : undefined, copy: picked() ? () => void writeClipboard(picked()).catch(showError) : undefined, paste, selectAll, find: () => find.openBar(false), replace: () => find.openBar(true) }}
        />
      )}
      <div className="cv-status">
        {inCode && <span>{active ? `Ln ${active}` : `${lines.length} lines`}</span>}
        {bl && mode === 'code' && <span className="cv-blame-on" title="Hover a line to see who changed it and when"><Icon name="user" size={14} /> {Object.keys(bl.commits).length} commit{Object.keys(bl.commits).length === 1 ? '' : 's'} · {new Set(Object.values(bl.commits).map((c) => c.email || c.author)).size} author{new Set(Object.values(bl.commits).map((c) => c.email || c.author)).size === 1 ? '' : 's'}</span>}
        {t && <span className="cv-found">{hits.length ? `${hits.length} match${hits.length === 1 ? '' : 'es'}` : 'no matches'}</span>}
        <span className="spacer" />
        {!file.binary && !viewer && (
          <>
            <span>{formatBytes(new Blob([file.content]).size)}</span>
            <span>{crlf ? 'CRLF' : 'LF'}</span>
            <span>UTF-8</span>
            <span>{lines.some((x) => x.startsWith('\t')) ? 'Tab' : `${unit} spaces`}</span>
          </>
        )}
        <span className="cv-lang">{viewer ? (/\.pdf$/i.test(file.path) ? 'PDF' : /\.(png|jpe?g|gif|webp|bmp|ico|avif|heic|heif|tiff?|icns)$/i.test(file.path) ? 'Image' : 'Binary') : file.binary ? 'Binary' : lang.name}</span>
        {file.truncated && <span className="cv-warn">first 1 MB shown</span>}
      </div>
    </div>
  );
}

export type FileMenuItem = { icon: ReactNode; label: string; run: () => void; danger?: boolean; disabled?: boolean; title?: string; checked?: boolean } | false;

/** The "⋯" menu of a file: wrap, copy and delete, out of the way of reading. */
function MoreMenu({ items }: { items: FileMenuItem[] }) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useTopLayer(open, () => setOpen(false), ref);
  const list = items.filter((i): i is Exclude<FileMenuItem, false> => !!i);
  if (!list.length) return null;
  return (
    <div className="pop-anchor cv-more" ref={ref}>
      <button className={`btn sm ghost cv-more-btn ${open ? 'on' : ''}`} onClick={() => setOpen((o) => !o)} title="More" aria-label="More actions" aria-expanded={open}>
        <svg width="14" height="14" viewBox="0 0 16 16" fill="currentColor" aria-hidden>
          <circle cx="8" cy="3.2" r="1.4" />
          <circle cx="8" cy="8" r="1.4" />
          <circle cx="8" cy="12.8" r="1.4" />
        </svg>
      </button>
      {open && (
        <Menu label="More actions" onClick={() => setOpen(false)}>
          {list.map((it, i) => (
            <Fragment key={it.label}>
              {it.danger && i > 0 && <MenuSep />}
              <MenuItem icon={it.icon} hint={it.checked ? <Icon name="ok" /> : undefined} danger={it.danger} disabled={it.disabled} title={it.title} onClick={it.run}>
                {it.label}
              </MenuItem>
            </Fragment>
          ))}
        </Menu>
      )}
    </div>
  );
}
