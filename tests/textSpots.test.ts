import { describe, expect, it } from 'vitest';
import { colOf, offsetOf, press } from '../src/renderer/pages/code/textSpots';

describe('from the opened file to the editor', () => {
  it('finds a place in the text', () => {
    const lines = ['one', '', 'three'];
    expect(offsetOf(lines, { line: 1, col: 2 })).toBe(2);
    expect(offsetOf(lines, { line: 2, col: 0 })).toBe(4);
    expect(offsetOf(lines, { line: 3, col: 5 })).toBe(10);
    // An empty line is drawn as a space: the place after it is still the empty line.
    expect(offsetOf(lines, { line: 2, col: 1 })).toBe(4);
  });

  it('counts a tab as the spaces it is drawn as', () => {
    expect(colOf('\t\tgo', 0, 4)).toBe(0);
    expect(colOf('\t\tgo', 4, 4)).toBe(1);
    expect(colOf('\t\tgo', 6, 4)).toBe(2);
    expect(colOf('\t\tgo', 9, 4)).toBe(3);
    expect(colOf('  a\tb', 4, 4)).toBe(4);
    expect(colOf('', 1, 4)).toBe(0);
  });

  it('applies the keys that started the editing, in order', () => {
    expect(press('start()', 5, 5, [{ k: 'insert', text: 'e' }, { k: 'insert', text: 'd' }])).toEqual({ text: 'started()', at: 7 });
    expect(press('one two', 0, 4, [{ k: 'insert', text: 'x' }])).toEqual({ text: 'xtwo', at: 1 });
    expect(press('one two', 0, 4, [{ k: 'back' }])).toEqual({ text: 'two', at: 0 });
    expect(press('ab', 1, 1, [{ k: 'delete' }, { k: 'back' }, { k: 'back' }])).toEqual({ text: '', at: 0 });
  });

  it('removes a whole emoji, never half of one', () => {
    expect(press('a😀b', 3, 3, [{ k: 'back' }])).toEqual({ text: 'ab', at: 1 });
    expect(press('a😀b', 1, 1, [{ k: 'delete' }])).toEqual({ text: 'ab', at: 1 });
  });
});
