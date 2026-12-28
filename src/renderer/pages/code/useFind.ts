import { useEffect, useLayoutEffect, useMemo, useRef, useState, type RefObject } from 'react';
import { layerOpen } from '../../components/ui/useTopLayer';
import { isMac } from '../../services/keys';
import { findAll, firstFrom, lineAt, lineStarts, type FindState, type Match } from './findText';

const NEW: FindState = { query: '', caps: false, word: false, into: '', replace: false };
/** Matches marked at once, around the current one: a letter can be in a large file 100,000 times. */
const MARKS = 2000;

interface FileText {
  lines: string[];
  /** What is on screen; another value when it was drawn anew. Null while the text isn't shown. */
  drawn: unknown;
  /** The file's panel, with the find bar in it. */
  panel: RefObject<HTMLElement | null>;
  scroller: RefObject<HTMLElement | null>;
  /** What is selected in the file. */
  picked: () => Match;
  /** Puts the cursor on a match. The hook scrolls to it. */
  show: (m: Match) => void;
  /** The element with a line's text (lines from 0), and how many drawn characters come before a place in it. */
  row: (line: number) => Element | null | undefined;
  shown?: (line: string, col: number) => number;
  /** The bar opens. */
  onOpen?: () => void;
  /** The bar was closed: the file has the keyboard again. `at` is the current match on screen. */
  onClosed: (at: Range | null) => void;
  /** The file can be changed. */
  canReplace: boolean;
  /** There is no text to look in, as in an image. */
  off?: boolean;
  /** Already looking, from this place on. */
  start?: { state: FindState; pos: number };
}

/** A part of a row's text. Text the row shows after the line itself, such as its author, comes last and is never reached. */
function rangeIn(row: Element, from: number, to: number): Range | null {
  const walk = document.createTreeWalker(row, NodeFilter.SHOW_TEXT);
  const range = document.createRange();
  let at = 0;
  let begun = false;
  for (let n = walk.nextNode(); n; n = walk.nextNode()) {
    const end = at + n.textContent!.length;
    if (!begun && from < end) {
      range.setStart(n, from - at);
      begun = true;
    }
    if (begun && to <= end) {
      range.setEnd(n, to - at);
      return range;
    }
    at = end;
  }
  return null;
}

/** Scrolls as little as needed; a match that is out of sight comes to the middle. */
function reveal(box: HTMLElement, range: Range) {
  const r = range.getBoundingClientRect();
  const b = box.getBoundingClientRect();
  if (r.top < b.top + r.height || r.bottom > b.bottom - 2 * r.height) box.scrollTop += (r.top + r.bottom - b.top - b.bottom) / 2;
  // The line numbers stay on the left, over the text.
  const gutter = 64;
  const left = r.left - b.left;
  if (left >= gutter && r.right < b.right - gutter) return;
  const x = left + box.scrollLeft;
  box.scrollLeft = x + r.width < b.width - gutter ? 0 : x - b.width / 2;
}

/** Finding text in the opened file: its keys, its matches, and the marks on them. The viewer and the editor share it. */
export function useFind({ lines, drawn, panel, scroller, picked, show, row, shown = (_, col) => col, onOpen, onClosed, canReplace, off, start }: FileText) {
  const [open, setOpen] = useState(!!start);
  const [state, setState] = useState(start?.state ?? NEW);
  /** Where it goes on from. With `end` the cursor was put there, which is only on a match when it covers one. */
  const [spot, setSpot] = useState<{ pos: number; end?: number }>({ pos: start?.pos ?? 0 });
  /** How many were just replaced at once, and what that made of the text: undone or changed, it no longer holds. */
  const [done, setDone] = useState<{ count: number; text: string } | null>(null);
  const text = useMemo(() => lines.join('\n'), [lines]);
  const starts = useMemo(() => lineStarts(lines), [lines]);
  const { query, caps, word } = state;
  const matches = useMemo(() => (open ? findAll(text, { query, caps, word }) : []), [open, text, query, caps, word]);
  const first = firstFrom(matches, spot.pos);
  const on = first >= 0 && (spot.end === undefined || (matches[first].start === spot.pos && matches[first].end === spot.end));
  const at = on ? first : -1;

  const bar = useRef<HTMLDivElement>(null);
  const queryField = useRef<HTMLInputElement>(null);
  const intoField = useRef<HTMLInputElement>(null);
  /** Asks to show the current match, and to put the cursor in a field, once the change is drawn. */
  const [wanted, want] = useState<{ focus?: RefObject<HTMLInputElement | null> } | null>(null);

  const rangeOf = (m: Match) => {
    const line = lineAt(starts, m.start);
    const el = row(line);
    return el ? rangeIn(el, shown(lines[line], m.start - starts[line]), shown(lines[line], m.end - starts[line])) : null;
  };

  useLayoutEffect(() => {
    if (!open || !drawn || typeof Highlight === 'undefined') return;
    const from = Math.max(0, first - MARKS / 2);
    const ranges = matches.slice(from, from + MARKS).map(rangeOf);
    const now = at >= 0 ? ranges.splice(at - from, 1)[0] : null;
    CSS.highlights.set('find', new Highlight(...ranges.filter((r) => r !== null)));
    CSS.highlights.set('find-now', now ? new Highlight(now) : new Highlight());
    return () => {
      CSS.highlights.delete('find');
      CSS.highlights.delete('find-now');
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open, matches, first, at, drawn]);

  useLayoutEffect(() => {
    if (!wanted) return;
    wanted.focus?.current?.focus({ preventScroll: true });
    wanted.focus?.current?.select();
    if (!matches[at]) return;
    show(matches[at]);
    const range = rangeOf(matches[at]);
    if (range && scroller.current) reveal(scroller.current, range);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [wanted]);

  const go = (pos: number, focus?: RefObject<HTMLInputElement | null>) => {
    setSpot({ pos });
    want({ focus });
  };
  const step = (by: 1 | -1) => {
    setDone(null);
    const n = matches.length;
    if (n) go(matches[(at >= 0 || by < 0 ? first + by + n : first) % n].start);
  };
  const change = (part: Partial<FindState>) => {
    setDone(null);
    setState((s) => ({ ...s, ...part }));
    if (part.into === undefined) go(spot.pos);
  };
  const openBar = (replace: boolean) => {
    // Pressed again while typing in the bar: the search stays as it is.
    const inBar = !!bar.current?.contains(document.activeElement);
    const sel = inBar ? null : picked();
    const seed = sel ? text.slice(sel.start, sel.end) : '';
    const next = seed && !seed.includes('\n') ? seed : query;
    replace &&= canReplace;
    setDone(null);
    setState((s) => ({ ...s, query: next, replace: replace || (open && s.replace) }));
    setOpen(true);
    onOpen?.();
    go(sel?.start ?? spot.pos, replace && next && !inBar ? intoField : queryField);
  };
  const close = () => {
    const now = matches[at] ? rangeOf(matches[at]) : null;
    setOpen(false);
    onClosed(now);
  };

  const keys = useRef<(e: KeyboardEvent) => (() => void) | null>(() => null);
  keys.current = (e) => {
    const target = e.target instanceof Element ? e.target : null;
    // Dialogs and menus come first, and a terminal has its own keys.
    if (off || e.defaultPrevented || layerOpen() || target?.closest('.term-xterm')) return null;
    const key = e.key.toLowerCase();
    const mod = isMac ? e.metaKey && !e.ctrlKey : e.ctrlKey && !e.metaKey;
    if (key === 'escape') return open && target && panel.current?.contains(target) ? close : null;
    if ((key === 'f3' && !mod && !e.altKey) || (isMac && mod && !e.altKey && key === 'g')) return open ? () => step(e.shiftKey ? -1 : 1) : () => openBar(false);
    if (!mod || e.shiftKey) return null;
    if (isMac && e.altKey && e.code === 'KeyF') return () => openBar(true); // ⌥ makes the key itself a "ƒ"
    if (e.altKey) return null;
    return key === 'f' ? () => openBar(false) : key === 'h' && !isMac ? () => openBar(true) : null;
  };
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const run = keys.current(e);
      if (!run) return;
      e.preventDefault();
      run();
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  return {
    open,
    state,
    matches,
    /** The current match; -1 when the cursor is somewhere else. */
    at,
    /** Lines with a match, from 1. */
    lines: useMemo(() => [...new Set(matches.map((m) => lineAt(starts, m.start) + 1))], [matches, starts]),
    openBar,
    step,
    close,
    /** Takes the bar away and leaves the focus where it is. */
    hide: () => setOpen(false),
    /** The cursor was moved in the file. */
    cursor: (pos: number, end: number) => open && setSpot((s) => (s.pos === pos && s.end === end ? s : { pos, end })),
    /** Something was replaced; it goes on from `pos`. The field gets the keyboard: a button with nothing left to do loses it. */
    replaced: (pos: number, all?: { count: number; text: string }) => {
      setDone(all ?? null);
      go(pos, intoField);
    },
    /** For the find bar. */
    bar: { ref: bar, queryField, intoField, state, count: matches.length, at, done: done?.text === text ? done.count : null, onChange: change, onStep: step, onClose: close },
  };
}
