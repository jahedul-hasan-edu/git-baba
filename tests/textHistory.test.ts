import { describe, expect, it } from 'vitest';
import { TextHistory } from '../src/renderer/pages/code/textHistory';

/** Types into the history the way the editor reports it. */
function typing(h: TextHistory, at: number, text: string) {
  for (const c of text) {
    h.record(h.text.slice(0, at) + c + h.text.slice(at), [at, at], [at + c.length, at + c.length]);
    at += c.length;
  }
}

describe('undo and redo in the code editor', () => {
  it('takes typing back word by word, and brings it back', () => {
    const h = new TextHistory('');
    typing(h, 0, 'let total = 1');
    const seen = [h.undo(), h.undo(), h.undo(), h.undo()].map((s) => s?.text);
    expect(seen).toEqual(['let total =', 'let total', 'let', '']);
    expect(h.undo()).toBeNull();
    expect([h.redo(), h.redo()].map((s) => s?.text)).toEqual(['let', 'let total']);
  });

  it('starts a new step on every line', () => {
    const h = new TextHistory('');
    typing(h, 0, 'a\nb');
    expect(h.undo()?.text).toBe('a');
  });

  it('keeps one pasted text as one step, with the selection it replaced', () => {
    const h = new TextHistory('one two three');
    h.record('one 2\n2 three', [4, 7], [7, 7]);
    expect(h.undo()).toEqual({ text: 'one two three', start: 4, end: 7 });
    expect(h.redo()).toEqual({ text: 'one 2\n2 three', start: 7, end: 7 });
  });

  it('joins a run of Backspace, and a run of Delete', () => {
    const h = new TextHistory('abcdef');
    h.record('abcde', [6, 6], [5, 5]);
    h.record('abcd', [5, 5], [4, 4]);
    expect(h.undo()).toEqual({ text: 'abcdef', start: 6, end: 6 });
    h.record('bcdef', [0, 0], [0, 0]);
    h.record('cdef', [0, 0], [0, 0]);
    expect(h.undo()?.text).toBe('abcdef');
  });

  it('knows which of several equal letters changed', () => {
    const h = new TextHistory('aaaa');
    h.record('aaa', [2, 2], [1, 1]);
    typing(h, 1, 'x');
    expect(h.text).toBe('axaa');
    expect([h.undo()?.text, h.undo()?.text, h.redo()?.text, h.redo()?.text]).toEqual(['aaa', 'aaaa', 'aaa', 'axaa']);
  });

  it('forgets what was undone once something new is typed', () => {
    const h = new TextHistory('');
    typing(h, 0, 'one two');
    h.undo();
    typing(h, 3, '!');
    expect(h.canRedo).toBe(false);
    expect(h.undo()?.text).toBe('one');
  });

  it('puts back exactly what was there after many random edits', () => {
    // A fixed sequence, so a failure is the same on every run.
    let seed = 7;
    const rnd = (n: number) => (seed = (seed * 1103515245 + 12345) % 2147483648) % n;
    const h = new TextHistory('start\ntext');
    const first = h.text;
    for (let i = 0; i < 400; i++) {
      const a = rnd(h.text.length + 1);
      const b = Math.min(h.text.length, a + rnd(4));
      const add = ['', 'a', ' ', '\n', 'word', 'aa'][rnd(6)];
      h.record(h.text.slice(0, a) + add + h.text.slice(b), [a, b], [a + add.length, a + add.length]);
    }
    const end = h.text;
    while (h.undo());
    expect(h.text).toBe(first);
    while (h.redo());
    expect(h.text).toBe(end);
  });
});
