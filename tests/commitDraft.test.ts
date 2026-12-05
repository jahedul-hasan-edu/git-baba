import { describe, expect, it } from 'vitest';
import type { ChangeKind, FileDiff } from '../src/shared/types';
import { buildDraft, humanize, type DraftFile } from '../src/renderer/services/commitDraft';

const diff = (path: string, added: string[] = [], removed: string[] = [], status: FileDiff['status'] = 'modified', oldPath = path): FileDiff => ({
  oldPath,
  newPath: path,
  status,
  binary: false,
  additions: added.length,
  deletions: removed.length,
  hunks: [
    {
      header: '@@',
      oldStart: 1,
      oldLines: removed.length,
      newStart: 1,
      newLines: added.length,
      lines: [...removed.map((content) => ({ type: 'del' as const, content })), ...added.map((content) => ({ type: 'add' as const, content }))],
    },
  ],
});
const file = (path: string, kind: ChangeKind, d?: FileDiff): DraftFile => ({ path, kind, add: d?.additions ?? 0, del: d?.deletions ?? 0, diff: d ?? null });
const total = (d: ReturnType<typeof buildDraft>) => `${d.type}${d.scope ? `(${d.scope})` : ''}: ${d.subject}`.length;

describe('humanize', () => {
  it('turns identifiers into words', () => {
    expect(humanize('RepoSyncBar')).toBe('repo sync bar');
    expect(humanize('commit_draft')).toBe('commit draft');
    expect(humanize('repo-nav')).toBe('repo nav');
    expect(humanize('HTMLParser')).toBe('html parser');
  });
});

describe('buildDraft', () => {
  it('names a dependency bump from package.json', () => {
    const d = buildDraft([file('package.json', 'modified', diff('package.json', ['    "react": "^18.3.0",'], ['    "react": "^18.2.0",']))]);
    expect(d.type).toBe('chore');
    expect(d.subject).toBe('bump react to ^18.3.0');
    expect(d.body).toContain('bump react ^18.2.0 → ^18.3.0');
  });

  it('describes added and removed dependencies', () => {
    const d = buildDraft([file('package.json', 'modified', diff('package.json', ['    "zod": "^3.0.0",'], ['    "joi": "^17.0.0",']))]);
    expect(d.subject).toBe('add zod and remove joi');
  });

  it('treats a lockfile on its own as housekeeping', () => {
    const d = buildDraft([file('package-lock.json', 'modified', diff('package-lock.json', ['"a": 1'], ['"a": 2']))]);
    expect(d.type).toBe('chore');
    expect(d.subject).toContain('package-lock.json');
  });

  it('calls a new component file a feature and names the component', () => {
    const d = buildDraft([file('src/renderer/components/RepoTabStrip.tsx', 'untracked', diff('src/renderer/components/RepoTabStrip.tsx', ['export function RepoTabStrip() {', '  return null;', '}'], [], 'added'))]);
    expect(d.type).toBe('feat');
    expect(d.subject).toBe('add RepoTabStrip component');
    expect(d.scope).toBe('components');
    expect(d.body).toContain('`RepoTabStrip`');
  });

  it('lists new functions in an existing file', () => {
    const d = buildDraft([file('src/lib/time.ts', 'modified', diff('src/lib/time.ts', ['export function formatDuration(ms: number) {', '  return ms;', '}', 'export const parseDuration = (s: string) => s;']))]);
    expect(d.type).toBe('feat');
    expect(d.subject).toBe('add formatDuration and parseDuration to time');
    expect(d.body).toContain('time.ts: add `formatDuration` and `parseDuration`');
  });

  it('recognises Python definitions', () => {
    const d = buildDraft([file('app/config.py', 'modified', diff('app/config.py', ['def parse_config(path):', '    return {}']))]);
    expect(d.type).toBe('feat');
    expect(d.subject).toBe('add parse_config to config');
  });

  it('documents a new README section', () => {
    const d = buildDraft([file('README.md', 'modified', diff('README.md', ['## Installation', 'Run npm install.']))]);
    expect(d.type).toBe('docs');
    expect(d.subject).toBe('add Installation section to readme');
  });

  it('adds tests for the suite that was written', () => {
    const d = buildDraft([file('tests/parser.test.ts', 'untracked', diff('tests/parser.test.ts', ["describe('parser', () => {", "  it('reads headers', () => {});", '});'], [], 'added'))]);
    expect(d.type).toBe('test');
    expect(d.subject).toBe('add tests for parser');
    expect(d.body).toContain('“reads headers”');
  });

  it('calls a stylesheet change a style change and names the rule', () => {
    const d = buildDraft([file('src/renderer/styles.css', 'modified', diff('src/renderer/styles.css', ['.rn-item { font-size: 13px; }', '.rn-subitem { font-size: 12px; }']))]);
    expect(d.type).toBe('style');
    expect(d.subject).toBe('update styles');
    expect(d.body).toContain('.rn-item');
  });

  it('names a single changed rule, and the sheet when several change', () => {
    const one = buildDraft([file('src/sidebar.css', 'modified', diff('src/sidebar.css', ['.side { color: red; }']))]);
    expect(one.subject).toBe('style .side');
    const many = buildDraft([file('src/sidebar.css', 'modified', diff('src/sidebar.css', ['.side { color: red; }', '.side-item { color: blue; }']))]);
    expect(many.subject).toBe('update sidebar styles');
  });

  it('spots a fix from the wording of the change', () => {
    const d = buildDraft([file('src/list.ts', 'modified', diff('src/list.ts', ['// fix crash when the list is empty', 'if (!items.length) return;'], ['items[0].run();']))]);
    expect(d.type).toBe('fix');
    expect(d.subject).toBe('fix list');
  });

  it('treats whitespace-only edits as formatting', () => {
    const d = buildDraft([file('src/a.ts', 'modified', diff('src/a.ts', ['if (x) {', '  run();'], ['if (x){', 'run();']))]);
    expect(d.type).toBe('style');
    expect(d.subject).toBe('format a');
  });

  it('treats comment-only edits as documentation', () => {
    const d = buildDraft([file('src/a.ts', 'modified', diff('src/a.ts', ['// Explains why the cache is cleared.'], ['// cache clear']))]);
    expect(d.type).toBe('docs');
  });

  it('describes a rename with both names', () => {
    const d = buildDraft([file('src/new-name.ts', 'renamed', diff('src/new-name.ts', [], [], 'renamed', 'src/old-name.ts'))]);
    expect(d.type).toBe('refactor');
    expect(d.subject).toBe('rename old-name.ts to new-name.ts');
    expect(d.body).toContain('Rename old-name.ts → new-name.ts');
  });

  it('describes removing files', () => {
    const d = buildDraft([file('src/legacy.ts', 'deleted', diff('src/legacy.ts', [], ['const a = 1;'], 'deleted'))]);
    expect(d.type).toBe('chore');
    expect(d.subject).toBe('remove legacy');
    expect(d.body).toBe('- Remove legacy.ts');
  });

  it('follows the branch name for ambiguous edits', () => {
    const edit = file('src/x.ts', 'modified', diff('src/x.ts', ['const total = a + b;'], ['const total = a - b;']));
    expect(buildDraft([edit], { branch: 'fix/login-redirect' }).type).toBe('fix');
    expect(buildDraft([edit], { branch: 'jahedul/feature/x' }).type).toBe('feat');
    expect(buildDraft([edit], { branch: 'main' }).type).toBe('refactor');
  });

  it('carries an issue reference from the branch name', () => {
    const edit = file('src/x.ts', 'modified', diff('src/x.ts', ['const a = 1;'], ['const a = 2;']));
    expect(buildDraft([edit], { branch: 'feature/PROJ-123-login' }).body).toMatch(/\n\nRefs PROJ-123$/);
    expect(buildDraft([edit], { branch: 'fix/issue-45-crash' }).body).toMatch(/\n\nRefs #45$/);
    expect(buildDraft([edit], { branch: 'feature/login' }).body).not.toContain('Refs');
  });

  it('keeps the whole subject line within 72 characters', () => {
    const files = ['AlphaServiceController', 'BetaRepositoryImplementation', 'GammaConfigurationLoader', 'DeltaNotificationDispatcher'].map((n) =>
      file(`src/services/${n}.ts`, 'modified', diff(`src/services/${n}.ts`, [`const ${n}Value = 1;`], [`const ${n}Value = 2;`])),
    );
    const d = buildDraft(files, { branch: 'feature/things' });
    expect(total(d)).toBeLessThanOrEqual(72);
    expect(d.subject.length).toBeGreaterThan(0);
  });

  it('groups a big change and counts the files beyond the first eight', () => {
    const files = Array.from({ length: 11 }, (_, n) => file(`src/m${n}.ts`, 'modified', diff(`src/m${n}.ts`, ['const a = 1;'], ['const a = 2;'])));
    const lines = buildDraft(files).body.split('\n');
    expect(lines).toHaveLength(9);
    expect(lines[8]).toMatch(/^- …and 3 more files/);
  });

  it('still produces something when no diff could be read', () => {
    const d = buildDraft([file('src/mystery.ts', 'modified'), file('assets/logo.png', 'untracked')]);
    expect(d.subject.length).toBeGreaterThan(0);
    expect(d.body).toContain('mystery.ts');
    expect(d.body).toContain('logo.png');
  });

  it('returns nothing for nothing staged', () => {
    expect(buildDraft([])).toEqual({ type: 'chore', scope: '', subject: '', body: '' });
  });
});
