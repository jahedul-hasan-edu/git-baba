import { readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { describe, expect, it } from 'vitest';

/*
 * What a machine can check of UI_CONSTITUTION.md. Every build runs it first (npm run check:ui).
 * The limits are what older code still has. They may only go down: when a change lowers one, lower it here too.
 */
const LIMITS = {
  'raw colours': 62,
  'raw font sizes': 3,
  'raw line heights': 23,
  'raw radii': 24,
  'raw spacings': 63,
  'one-off shadows': 17,
  '!important': 98,
  'repeated selectors': 259,
  'restyled shared parts': 29,
  'raw colours in markup': 34,
  'inline styles': 250,
  'hand-written buttons': 685,
  'stories that depend on chance or the clock': 1,
};
/** It may only go up. */
const STORIES = 437;

const PACKAGES = ['react', 'react-dom', '@tauri-apps/api', '@xterm/xterm', '@xterm/addon-fit', '@fontsource-variable/inter', 'pdfjs-dist'];

/** Components that still have no stories. */
const NO_STORIES = [
  'components/AppHeader.tsx',
  'components/DoneToast.tsx',
  'components/FileList.tsx',
  'components/Hourglass.tsx',
  'components/PaneIcon.tsx',
  'components/ProviderMono.tsx',
  'components/TitleBar.tsx',
  'pages/github/PullRequestsTab.tsx',
  'pages/github/actions/PipelineGraph.tsx',
  'pages/repoSettings/RepoAccess.tsx',
  'pages/workspace/WorkspacePage.tsx',
];

/** The dialog itself, and the panels and full-window views that are no dialog to look at. */
const DIALOG_ROLES = [
  'components/NotificationBell.tsx',
  'components/RepoSwitcher.tsx',
  'components/terminal/TerminalHost.tsx',
  'components/ui/Modal.tsx',
  'pages/RepoView.tsx',
  'pages/history/CompareStudio.tsx',
  'pages/history/DiffTheater.tsx',
];

/** Everything else shows Baba through these, which keep it out of dialogs. */
const BIG_BABA = ['components/AppLoader.tsx', 'components/ui/Loading.tsx', 'pages/github/actions/shared.tsx'];

const repo = join(__dirname, '..');
const root = join(repo, 'src/renderer');
const file = (path: string) => readFileSync(join(repo, path), 'utf8').replace(/\r\n/g, '\n');
const files = (readdirSync(root, { recursive: true }) as string[]).map((f) => f.replace(/\\/g, '/')).sort();
const sources = new Map(files.filter((f) => /\.(css|tsx?)$/.test(f)).map((f) => [f, file(`src/renderer/${f}`)]));
const read = (match: RegExp, skip?: RegExp) => [...sources].filter(([f]) => match.test(f) && !skip?.test(f)).map(([, text]) => text).join('\n');
const having = (match: RegExp, what: RegExp, skip?: RegExp) => [...sources].filter(([f, text]) => match.test(f) && !skip?.test(f) && what.test(text)).map(([f]) => f);
const plain = (text: string) => text.replace(/\/\*[\s\S]*?\*\//g, '');
const found = (text: string, what: RegExp) => text.match(what) ?? [];

const STORY = /\.stories\.tsx$/;
const tokens = plain(file('src/renderer/styles/tokens.css'));
const css = plain(read(/\.css$/, /tokens\.css$/));
const tsx = read(/\.tsx$/);
const app = read(/\.tsx?$/, STORY);
const stories = read(STORY);

/** Top-level selectors written more than once. */
function repeated() {
  const flat = css.replace(/@[\w-]+[^{;]*\{(?:[^{}]*\{[^{}]*\})*[^{}]*\}/g, '');
  const selectors = [...flat.matchAll(/([^{}]+)\{[^{}]*\}/g)].map((m) => m[1].trim().replace(/\s+/g, ' '));
  return selectors.filter((s, i) => selectors.indexOf(s) !== i);
}

/** "light --bg: #f5f7fa" for every token of every theme. */
const themeTokens = [...tokens.matchAll(/:root(?:\[data-theme='(\w+)'\])?\s*\{([^}]*)\}/g)].flatMap(([, theme = 'dusk', body]) =>
  [...body.matchAll(/([\w-]+)\s*:\s*([^;]+);/g)].map((m) => `${theme} ${m[1]}: ${m[2].trim().replace(/\s+/g, ' ')}`),
);

const left: Record<keyof typeof LIMITS, string[]> = {
  'raw colours': found(css, /#[0-9a-f]{3,8}\b|rgba?\(\s*\d/gi),
  'raw font sizes': found(css, /font-size:\s*[\d.]+[^;}]*/g),
  'raw line heights': found(css, /line-height:\s*[\d.]+px/g),
  'raw radii': found(css, /border(?:-\w+)*-radius:[^;}]*\dpx/g),
  'raw spacings': found(css, /[\s;{](?:padding|margin|gap|row-gap|column-gap)(?:-\w+)*:[^;}]*?\b(?!1px)\d+px/g),
  'one-off shadows': found(css, /(?:box|text)-shadow:[^;}]+/g).filter((s) => !/:\s*(?:none|var\()|inset|\b0 0 0 /.test(s)),
  '!important': found(css, /!important/g),
  'repeated selectors': repeated(),
  'restyled shared parts': found(plain(sources.get('styles.css')!), /\.(?:ui-|modal\b)[\w-]*/g),
  'raw colours in markup': found(app, /['"`]#[0-9a-f]{3,8}['"`]|['"`]rgba?\(\s*\d/gi),
  'inline styles': found(tsx, /style=\{/g),
  'hand-written buttons': found(tsx, /<button\b/g),
  'stories that depend on chance or the clock': found(stories, /Math\.random|Date\.now|new Date\(\)/g),
};

describe('UI constitution', () => {
  it.each(Object.keys(LIMITS) as (keyof typeof LIMITS)[])('has no new %s', (what) => {
    expect(left[what].length, `${what}: see UI_CONSTITUTION.md, sections 3, 4 and 9`).toBeLessThanOrEqual(LIMITS[what]);
  });

  it('2. changes tokens and themes only with approval', () => {
    const approved = file('tests/approvedTokens.txt').trim().split('\n');
    expect(themeTokens.filter((t) => !approved.includes(t)), 'new or changed tokens: ask first, then add them to tests/approvedTokens.txt').toEqual([]);
    expect(approved.filter((t) => !themeTokens.includes(t)), 'approved tokens that are gone or changed').toEqual([]);
  });
  it('2. keeps themes in tokens.css', () => {
    expect(found(css, /\[data-theme|prefers-color-scheme/g)).toEqual([]);
  });
  it('2. knows every token it uses', () => {
    const known = new Set(found(tokens + css + tsx + read(/\.ts$/), /--[\w-]+(?=['"`\]]*\s*(?:as string\]?)?\s*[:,])/g));
    const used = new Set([...css.matchAll(/var\((--[\w-]+)\)/g)].map((m) => m[1]));
    expect([...used].filter((v) => !known.has(v))).toEqual([]);
  });

  it('3. brings in no other packages', () => {
    const imported = [...app.matchAll(/^(?:import\b[^'"(]*|export [\w\s{},*]*\bfrom\s*)['"]([^.'"][^'"]*)['"]|\bimport\(\s*['"]([^.'"][^'"]*)['"]/gm)].map((m) => m[1] ?? m[2]);
    expect(imported.filter((name) => !PACKAGES.some((p) => name === p || name.startsWith(`${p}/`)))).toEqual([]);
  });
  it('4. has no Tailwind', () => {
    const { dependencies, devDependencies } = JSON.parse(file('package.json'));
    expect(Object.keys({ ...dependencies, ...devDependencies }).filter((name) => /tailwind/.test(name))).toEqual([]);
    expect(css).not.toMatch(/@(?:tailwind|apply|theme)\b/);
    expect(found(tsx, /className=(?:"[^"]*|\{`[^`]*)-\[[^\]\s]+\]/g)).toEqual([]);
  });

  it('5. has no loader but Baba, and none in a dialog', () => {
    const turning = [...css.matchAll(/@keyframes ([\w-]+)[^@]*?rotate\(360deg\)/g)].map((m) => m[1]);
    expect(turning).toEqual(['ui-baba-turn']);
    expect(css + tsx).not.toMatch(/skeleton|shimmer/i);
    expect(having(/\.tsx$/, /<Baba\b/, STORY)).toEqual(BIG_BABA);
  });
  it('6. builds dialogs with Modal', () => {
    expect(having(/\.tsx$/, /role=[^>]*?['"](?:alert)?dialog['"]|role: '(?:alert)?dialog'|aria-modal/, STORY)).toEqual([...DIALOG_ROLES].sort());
    expect(found(css, /\.modal[^{\n]*:has/g)).toEqual([]);
    expect(found(app, /\b(?:window\.)?(?:alert|confirm|prompt)\(\s*['"`]/g)).toEqual([]);
  });

  it('9. has stories for every component', () => {
    const missing = having(/^(?:components|dialogs|pages)\/.*\.tsx$/, /export (?:default )?(?:function|const) [A-Z]/, STORY).filter((f) => !sources.has(f.replace('.tsx', '.stories.tsx')));
    expect(missing).toEqual([...NO_STORIES].sort());
    expect(found(stories, /\bmeta\.story\(|\.extend\(/g).length, 'stories were removed').toBeGreaterThanOrEqual(STORIES);
  });
  it('9. draws stories without the backend', () => {
    expect(found(stories, /@tauri-apps/g)).toEqual([]);
  });

  it('is there, and AGENTS.md points to it', () => {
    expect(found(file('UI_CONSTITUTION.md'), /^## \d+\. /gm)).toHaveLength(14);
    // Storybook rewrites its own section.
    expect(file('AGENTS.md').replace(/<!-- BEGIN:storybook[\s\S]*END:storybook-skills -->/, '')).toContain('UI_CONSTITUTION.md');
  });
});
