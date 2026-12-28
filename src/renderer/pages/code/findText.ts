/** What to look for in a file, and what to put in its place. */
export interface FindState {
  query: string;
  /** Capital and small letters are different. */
  caps: boolean;
  /** Not inside a longer word. */
  word: boolean;
  /** The replacement, taken as it is. */
  into: string;
  /** The replace row is shown. */
  replace: boolean;
}

/** From `start` up to `end` in the text. */
export interface Match {
  start: number;
  end: number;
}

const WORD = '[\\p{L}\\p{N}_]';
const isWord = new RegExp(WORD, 'u');

export function findAll(text: string, { query, caps, word }: Pick<FindState, 'query' | 'caps' | 'word'>): Match[] {
  if (!query) return [];
  const letters = [...query];
  let source = query.replace(/[\\^$.*+?()[\]{}|/]/g, '\\$&');
  // A search that begins or ends with a sign, such as "start(", has no word to finish on that side.
  if (word && isWord.test(letters[0])) source = `(?<!${WORD})${source}`;
  if (word && isWord.test(letters.at(-1)!)) source += `(?!${WORD})`;
  return Array.from(text.matchAll(new RegExp(source, caps ? 'gu' : 'giu')), (m) => ({ start: m.index, end: m.index + m[0].length }));
}

/** The first match at or after `pos`, or the first of all when there is none; -1 without matches. */
export function firstFrom(matches: Match[], pos: number): number {
  let lo = 0;
  let hi = matches.length;
  while (lo < hi) {
    const mid = (lo + hi) >> 1;
    if (matches[mid].start < pos) lo = mid + 1;
    else hi = mid;
  }
  return lo < matches.length ? lo : matches.length ? 0 : -1;
}

/** The text with every match replaced, and where a place in the old text is now. */
export function replaceMatches(text: string, matches: Match[], into: string): { text: string; moved: (pos: number) => number } {
  const parts: string[] = [];
  let from = 0;
  for (const m of matches) {
    parts.push(text.slice(from, m.start), into);
    from = m.end;
  }
  parts.push(text.slice(from));
  return {
    text: parts.join(''),
    moved: (pos) => {
      let shift = 0;
      for (const m of matches) {
        if (m.start >= pos) break;
        if (m.end > pos) return m.start + shift + into.length;
        shift += into.length - (m.end - m.start);
      }
      return pos + shift;
    },
  };
}

/** Where each line begins. */
export function lineStarts(lines: string[]): number[] {
  let at = 0;
  return lines.map((l) => {
    const start = at;
    at += l.length + 1;
    return start;
  });
}

/** The line (from 0) that `pos` is in. */
export function lineAt(starts: number[], pos: number): number {
  let lo = 0;
  let hi = starts.length - 1;
  while (lo < hi) {
    const mid = (lo + hi + 1) >> 1;
    if (starts[mid] <= pos) lo = mid;
    else hi = mid - 1;
  }
  return lo;
}
