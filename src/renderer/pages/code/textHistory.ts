/** The editor's text at one moment, and what is selected in it. */
export interface Snapshot {
  text: string;
  start: number;
  end: number;
}

type Range = [number, number];

/** One undo step: at `at`, `removed` was replaced by `added`. */
interface Step {
  at: number;
  removed: string;
  added: string;
  before: Range;
  after: Range;
}

const MAX_STEPS = 1000;
const isSpace = (c: string) => /\s/.test(c);
const one = (s: string) => [...s].length === 1;

/**
 * Undo and redo for the code editor. The browser's own history is lost as soon as the app changes the text itself
 * (Tab, the menu's Paste), and it takes typing back letter by letter. This one takes it back word by word.
 */
export class TextHistory {
  private done: Step[] = [];
  private undone: Step[] = [];
  /** The last step may still grow with the next letter. */
  private open = false;

  constructor(public text: string) {}

  get canUndo() {
    return this.done.length > 0;
  }
  get canRedo() {
    return this.undone.length > 0;
  }

  /** The text became `text`; the selection was `before` and is now `after`. */
  record(text: string, before: Range, after: Range) {
    const old = this.text;
    if (text === old) return;
    // The caret says where it happened: in "aaa", the letters alone don't.
    const most = Math.min(old.length, text.length, before[0], after[1]);
    let at = 0;
    while (at < most && old[at] === text[at]) at++;
    let tail = 0;
    while (tail < Math.min(old.length, text.length) - at && old[old.length - 1 - tail] === text[text.length - 1 - tail]) tail++;
    const step: Step = { at, removed: old.slice(at, old.length - tail), added: text.slice(at, text.length - tail), before, after };
    this.text = text;
    this.undone = [];
    if (!this.open || !this.join(step)) this.done.push(step);
    // A Tab, a paste or a cut stays a step of its own.
    this.open = one(step.added + step.removed);
    if (this.done.length > MAX_STEPS) this.done.shift();
  }

  /** Letters of one word, or a run of Backspace or Delete, become one step. */
  private join(step: Step): boolean {
    const last = this.done.at(-1);
    if (!last) return false;
    if (!step.removed && !last.removed && one(step.added) && step.at === last.at + last.added.length) {
      if (isSpace(step.added) && (step.added === '\n' || !isSpace(last.added.at(-1)!))) return false;
      last.added += step.added;
    } else if (!step.added && !last.added && one(step.removed) && step.at + step.removed.length === last.at) {
      if (isSpace(step.removed) && !isSpace(last.removed[0])) return false;
      last.at = step.at;
      last.removed = step.removed + last.removed;
    } else if (!step.added && !last.added && one(step.removed) && step.at === last.at) {
      if (isSpace(step.removed) && !isSpace(last.removed.at(-1)!)) return false;
      last.removed += step.removed;
    } else return false;
    last.after = step.after;
    return true;
  }

  undo(): Snapshot | null {
    const s = this.done.pop();
    if (!s) return null;
    this.undone.push(s);
    this.open = false;
    this.text = this.text.slice(0, s.at) + s.removed + this.text.slice(s.at + s.added.length);
    return { text: this.text, start: s.before[0], end: s.before[1] };
  }

  redo(): Snapshot | null {
    const s = this.undone.pop();
    if (!s) return null;
    this.done.push(s);
    this.open = false;
    this.text = this.text.slice(0, s.at) + s.added + this.text.slice(s.at + s.removed.length);
    return { text: this.text, start: s.after[0], end: s.after[1] };
  }
}
