import type { FindState } from './findText';

/** A place in a file: the line (from 1) and how many characters of it come before. */
export interface Spot {
  line: number;
  col: number;
}

/** What was pressed in an opened file to start editing it. */
export type EditKey = { k: 'insert'; text: string } | { k: 'back' } | { k: 'delete' };

/** Where editing starts: the selection, the keys that started it, and how far the file was scrolled. */
export interface EditStart {
  from: Spot;
  to: Spot;
  keys: EditKey[];
  top: number;
  /** Replacing started it: what to look for from here on, and which to replace right away. */
  find?: { state: FindState; run: 'one' | 'all' };
}

export const offsetOf = (lines: string[], { line, col }: Spot): number => {
  let at = 0;
  for (let i = 0; i < Math.min(line - 1, lines.length); i++) at += lines[i].length + 1;
  return at + Math.min(col, lines[line - 1]?.length ?? 0);
};

/** The text with the keys applied, and where the caret ends up. */
export function press(text: string, start: number, end: number, keys: EditKey[]): { text: string; at: number } {
  for (const key of keys) {
    if (key.k !== 'insert' && start === end) {
      if (key.k === 'back') start -= [...text.slice(Math.max(0, start - 2), start)].at(-1)?.length ?? 0;
      else end += [...text.slice(end, end + 2)][0]?.length ?? 0;
    }
    const add = key.k === 'insert' ? key.text : '';
    text = text.slice(0, start) + add + text.slice(end);
    start = end = start + add.length;
  }
  return { text, at: start };
}

/** The viewer draws a tab as `unit` spaces: how many characters of the line are in its first `shown` drawn ones. */
export function colOf(line: string, shown: number, unit: number): number {
  let i = 0;
  let width = 0;
  while (i < line.length && (line[i] === ' ' || line[i] === '\t')) {
    if (width >= shown) return i;
    width += line[i++] === '\t' ? unit : 1;
  }
  return Math.min(line.length, i + Math.max(0, shown - width));
}

/** The other way round: how many drawn characters come before `col`. */
export function shownOf(line: string, col: number, unit: number): number {
  const lead = /^[ \t]*/.exec(line.slice(0, col))![0];
  return col + (lead.split('\t').length - 1) * (unit - 1);
}

/** One end of a selection in the viewer's table, as a place in the file. */
function spotAt(node: Node, offset: number, lines: string[], unit: number): Spot {
  const el = node instanceof Element ? node : node.parentElement!;
  const row = el.closest('tr');
  if (!row) return offset === 0 ? { line: 1, col: 0 } : { line: lines.length, col: lines.at(-1)!.length };
  const line = Number(row.dataset.ln);
  const code = row.querySelector('td.lc');
  if (!code?.contains(node)) return { line, col: 0 };
  const before = document.createRange();
  before.setStart(code, 0);
  before.setEnd(node, offset);
  return { line, col: colOf(lines[line - 1], before.toString().length, unit) };
}

/** The selection inside the viewer's code; null when there is none, or it reaches outside. */
export function spotsIn(code: HTMLElement, lines: string[], unit: number): { from: Spot; to: Spot } | null {
  const sel = window.getSelection();
  if (!sel?.rangeCount) return null;
  const r = sel.getRangeAt(0);
  if (!code.contains(r.startContainer) || !code.contains(r.endContainer)) return null;
  return { from: spotAt(r.startContainer, r.startOffset, lines, unit), to: spotAt(r.endContainer, r.endOffset, lines, unit) };
}
