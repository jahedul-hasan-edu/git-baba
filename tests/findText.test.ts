import { describe, expect, it } from 'vitest';
import { findAll, firstFrom, lineAt, lineStarts, replaceMatches } from '../src/renderer/pages/code/findText';

const plain = { caps: false, word: false };
const found = (text: string, query: string, how = plain) => findAll(text, { query, ...how }).map((m) => text.slice(m.start, m.end));

describe('find in a file', () => {
  it('finds nothing for an empty search', () => {
    expect(found('abc', '')).toEqual([]);
  });

  it('ignores capital letters unless asked', () => {
    expect(found('Port port PORT', 'port')).toEqual(['Port', 'port', 'PORT']);
    expect(found('Port port PORT', 'port', { ...plain, caps: true })).toEqual(['port']);
  });

  it('takes every sign as it is', () => {
    for (const q of ['a.b', 'f(x)', '[0]', '$&', 'a|b', '^x', 'c:\\d', '{2}', 'a+b*c?', '//', 'x-y', '\t']) {
      expect(found(`axb ${q} ${q}`, q), q).toEqual([q, q]);
    }
  });

  it('finds whole words, also in other languages', () => {
    const word = { ...plain, word: true };
    expect(found('port ports port_a report port.', 'port', word)).toHaveLength(2);
    expect(found('größe größer', 'größe', word)).toHaveLength(1);
    // The bracket ends the search: what follows it does not matter.
    expect(found('start(now) restart(now)', 'start(', word)).toHaveLength(1);
  });

  it('keeps its place when a letter has another length in lower case', () => {
    expect(findAll('İİ port', { query: 'PORT', ...plain })).toEqual([{ start: 3, end: 7 }]);
    expect(findAll('😀 port 😀', { query: '😀', ...plain })).toEqual([{ start: 0, end: 2 }, { start: 8, end: 10 }]);
  });

  it('counts matches that touch once', () => {
    expect(findAll('aaaa', { query: 'aa', ...plain })).toEqual([{ start: 0, end: 2 }, { start: 2, end: 4 }]);
  });

  it('goes on from a place, and starts again after the last one', () => {
    const all = findAll('a-a-a', { query: 'a', ...plain });
    expect([0, 1, 2, 4, 5].map((pos) => firstFrom(all, pos))).toEqual([0, 1, 1, 2, 0]);
    expect(firstFrom([], 3)).toBe(-1);
  });
});

describe('replace all', () => {
  it('puts the replacement in as it is', () => {
    const text = 'one two one';
    const all = findAll(text, { query: 'one', ...plain });
    expect(replaceMatches(text, all, '$& $1 \\n').text).toBe('$& $1 \\n two $& $1 \\n');
    expect(replaceMatches(text, all, '').text).toBe(' two ');
    // The replacement holds the search itself: it is not replaced again.
    expect(replaceMatches(text, all, 'one one').text).toBe('one one two one one');
  });

  it('knows where the cursor is afterwards', () => {
    const text = 'ab ab ab';
    const { text: now, moved } = replaceMatches(text, findAll(text, { query: 'ab', ...plain }), 'long');
    expect(now).toBe('long long long');
    // Before the first, inside the second (goes behind it), right after it, and at the end.
    expect([0, 4, 5, 8].map(moved)).toEqual([0, 9, 9, 14]);
  });

  it('is quick in a large file', () => {
    const text = 'const value = 1;\n'.repeat(60_000);
    const all = findAll(text, { query: 'e', ...plain });
    const start = performance.now();
    expect(replaceMatches(text, all, 'E').text.length).toBe(text.length);
    expect(performance.now() - start).toBeLessThan(1000);
  });
});

it('tells the line of a place', () => {
  const lines = ['ab', '', 'cde'];
  const starts = lineStarts(lines);
  expect(starts).toEqual([0, 3, 4]);
  expect([0, 2, 3, 4, 7].map((pos) => lineAt(starts, pos))).toEqual([0, 0, 1, 2, 2]);
});
