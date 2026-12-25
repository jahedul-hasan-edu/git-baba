import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

/*
 * Keeps the design system from drifting (DESIGN_SYSTEM.md). The numbers are what is left to move over; they may
 * only go down. When a change lowers one, lower it here too.
 */
const LIMITS = { rawColours: 64, important: 99, inlineStyles: 250, rawButtons: 686 };

const root = join(__dirname, '../src/renderer');
const files = (readdirSync(root, { recursive: true }) as string[]).map((f) => f.replace(/\\/g, '/'));
const read = (match: RegExp, skip?: RegExp) => files.filter((f) => match.test(f) && !skip?.test(f)).map((f) => readFileSync(join(root, f), 'utf8')).join('\n');
const css = read(/\.css$/, /tokens\.css$/);
const tsx = read(/\.tsx$/);
const count = (text: string, what: RegExp) => (text.match(what) ?? []).length;

describe('design system', () => {
  it('takes colours from tokens.css', () => {
    expect(count(css, /#[0-9a-f]{3,8}\b|rgba?\(\s*\d/gi)).toBeLessThanOrEqual(LIMITS.rawColours);
  });
  it('does not fight itself with !important', () => {
    expect(count(css, /!important/g)).toBeLessThanOrEqual(LIMITS.important);
  });
  it('keeps styles out of the markup', () => {
    expect(count(tsx, /style=\{/g)).toBeLessThanOrEqual(LIMITS.inlineStyles);
  });
  it('has no loader but Baba', () => {
    const turning = [...css.matchAll(/@keyframes ([\w-]+)[^@]*?rotate\(360deg\)/g)].map((m) => m[1]);
    expect(turning).toEqual(['ui-baba-turn']);
    expect(css + tsx).not.toMatch(/skeleton|shimmer/i);
  });
  it('uses the shared Button', () => {
    expect(count(tsx, /<button\b/g)).toBeLessThanOrEqual(LIMITS.rawButtons);
  });
  it('sizes dialogs only with the Modal size', () => {
    expect(count(css, /\.modal[^{\n]*:has/g)).toBe(0);
  });
  it('knows every token it uses', () => {
    const tokens = readFileSync(join(root, 'styles/tokens.css'), 'utf8');
    const known = new Set((tokens + css + tsx + read(/\.ts$/)).match(/--[\w-]+(?=['"`\]]*\s*(?:as string\]?)?\s*[:,])/g));
    const used = new Set([...css.matchAll(/var\((--[\w-]+)\)/g)].map((m) => m[1]));
    expect([...used].filter((v) => !known.has(v))).toEqual([]);
  });
});
