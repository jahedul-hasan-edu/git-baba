import type { ChangeKind, FileDiff } from '../../shared/types';

/**
 * "Generate" for commit messages — rules, not AI. Nothing leaves the computer and nothing is guessed from outside the
 * change: it reads the staged diffs themselves (what was added, removed or renamed, which functions / components /
 * CSS rules / tests / dependencies were touched) plus the branch name, and turns that into a conventional-commit
 * type, a short summary and a bulleted description.
 */

export interface DraftFile {
  path: string;
  kind: ChangeKind;
  add: number;
  del: number;
  /** The staged diff, when it could be read (binary or unreadable files are described from their path and kind). */
  diff?: FileDiff | null;
}

export interface Draft {
  type: string;
  scope: string;
  subject: string;
  body: string;
}

export interface DraftContext {
  branch: string | null;
}

// ------------------------------------------------------------------ names

const baseName = (p: string) => p.slice(p.lastIndexOf('/') + 1);
const dirName = (p: string) => (p.includes('/') ? p.slice(0, p.lastIndexOf('/')) : '');
const stemOf = (p: string) =>
  baseName(p)
    .replace(/\.(test|spec)(?=\.)/i, '')
    .replace(/\.[^.]+$/, '');
const unique = <T>(xs: T[]): T[] => [...new Set(xs)];

/** "RepoSyncBar" / "repo_sync_bar" / "repo-sync-bar" → "repo sync bar". */
export function humanize(name: string): string {
  return name
    .replace(/([a-z0-9])([A-Z])/g, '$1 $2')
    .replace(/([A-Z]+)([A-Z][a-z])/g, '$1 $2')
    .replace(/[_\-.]+/g, ' ')
    .trim()
    .toLowerCase();
}

/** The name a file is known by in a sentence: its stem ("index" files use their folder). */
function topicOfPath(path: string): string {
  let s = stemOf(path);
  if (/^(index|main|mod|__init__)$/i.test(s)) s = dirName(path).split('/').pop() || s;
  return humanize(s);
}

// ------------------------------------------------------------------ file categories

type Cat = 'docs' | 'test' | 'style' | 'deps' | 'config' | 'asset' | 'code';

const LOCKFILE = /(^|\/)(package-lock\.json|npm-shrinkwrap\.json|yarn\.lock|pnpm-lock\.yaml|cargo\.lock|go\.sum|poetry\.lock|pipfile\.lock|gemfile\.lock|composer\.lock)$/i;
const MANIFEST = /(^|\/)(package\.json|cargo\.toml|go\.mod|requirements[^/]*\.txt|pyproject\.toml|gemfile|composer\.json|pom\.xml|build\.gradle(\.kts)?)$/i;

function categoryOf(path: string): Cat {
  const p = path.toLowerCase();
  if (LOCKFILE.test(p) || MANIFEST.test(p)) return 'deps';
  if (/(\.|_|-)(test|spec)s?[._-]/.test(p) || /(^|\/)(__tests__|tests?|spec|e2e)\//.test(p) || /(^|\/)test_[^/]+$/.test(p) || /_test\.(go|py|rs)$/.test(p)) return 'test';
  if (/\.(md|mdx|markdown|rst|adoc|txt)$/.test(p) || /(^|\/)(docs?|documentation)\//.test(p) || /(^|\/)(readme|changelog|license|contributing)(\.|$)/.test(p)) return 'docs';
  if (/\.(css|scss|sass|less|styl|pcss)$/.test(p)) return 'style';
  if (
    /(^|\/)(\.github|\.gitlab|\.circleci|\.husky|\.vscode)\//.test(p) ||
    /(^|\/)(dockerfile|docker-compose[^/]*|jenkinsfile|makefile|\.gitignore|\.gitattributes|\.editorconfig|\.prettierrc[^/]*|\.eslintrc[^/]*|\.eslintignore|\.npmrc|\.nvmrc|tsconfig[^/]*\.json|jsconfig\.json|\.babelrc)$/.test(p) ||
    /(^|\/)[^/]*\.config\.[a-z]+$/.test(p) ||
    (/\.(ya?ml|toml|ini)$/.test(p) && !/(^|\/)(src|lib|app)\//.test(p))
  )
    return 'config';
  if (/\.(png|jpe?g|gif|svg|ico|webp|avif|woff2?|ttf|otf|eot|mp4|mp3|pdf|icns)$/.test(p)) return 'asset';
  return 'code';
}

// ------------------------------------------------------------------ reading a diff

type SymKind = 'function' | 'component' | 'class' | 'type' | 'constant' | 'test' | 'suite' | 'rule' | 'heading' | 'table';
interface Sym {
  name: string;
  kind: SymKind;
  exported: boolean;
}
const symKey = (s: Sym) => `${s.kind}:${s.name}`;

function changedLines(d?: FileDiff | null): { added: string[]; removed: string[] } {
  const out = { added: [] as string[], removed: [] as string[] };
  if (!d || d.binary) return out;
  let n = 0;
  for (const h of d.hunks)
    for (const l of h.lines) {
      if (l.type === 'add') out.added.push(l.content);
      else if (l.type === 'del') out.removed.push(l.content);
      if (++n > 6000) return out; // a huge diff is sampled, not read to the end
    }
  return out;
}

const JS_DECLS: [RegExp, SymKind][] = [
  [/^(export\s+)?(?:default\s+)?(?:async\s+)?function\*?\s+([A-Za-z_$][\w$]*)/, 'function'],
  [/^(export\s+)?(?:default\s+)?(?:abstract\s+)?class\s+([A-Za-z_$][\w$]*)/, 'class'],
  [/^(export\s+)?(?:declare\s+)?interface\s+([A-Za-z_$][\w$]*)/, 'type'],
  [/^(export\s+)?(?:declare\s+)?type\s+([A-Za-z_$][\w$]*)\s*(?:<[^=]*>)?\s*=/, 'type'],
  [/^(export\s+)?(?:declare\s+)?(?:const\s+)?enum\s+([A-Za-z_$][\w$]*)/, 'type'],
  [/^(export\s+)?(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*(?::[^=]+)?=\s*(?:async\s*)?(?:\([^)]*\)|[A-Za-z_$][\w$]*)\s*(?::[^=]+)?=>/, 'function'],
  [/^(export\s+)?(?:const|let|var)\s+([A-Za-z_$][\w$]*)\s*=\s*(?:React\.)?(?:memo|forwardRef|lazy|createContext)\b/, 'function'],
  [/^(export\s+)?(?:const|let|var)\s+([A-Z][A-Z0-9_]{2,})\s*(?::[^=]+)?=/, 'constant'],
];
const TEST_CASE = /^(?:it|test)(?:\.(?:only|skip|each\b[^(]*))?\s*\(\s*(['"`])((?:(?!\1).)+)\1/;
const TEST_SUITE = /^describe(?:\.(?:only|skip))?\s*\(\s*(['"`])((?:(?!\1).)+)\1/;

function extractSymbols(path: string, cat: Cat, lines: string[]): Sym[] {
  const out: Sym[] = [];
  const seen = new Set<string>();
  const push = (name: string, kind: SymKind, exported = false) => {
    if (!name || name.length > 60) return;
    const k = `${kind}:${name}`;
    if (seen.has(k)) return;
    seen.add(k);
    out.push({ name, kind, exported });
  };
  const lower = path.toLowerCase();
  const ext = lower.slice(lower.lastIndexOf('.') + 1);
  const jsLike = /^(m?[jt]sx?|cjs|vue|svelte)$/.test(ext);
  const jsx = /^(tsx|jsx|vue|svelte)$/.test(ext);
  for (const raw of lines) {
    const t = (raw.length > 400 ? raw.slice(0, 400) : raw).trim();
    if (!t) continue;
    const indent = raw.length - raw.trimStart().length;
    if (cat === 'docs') {
      const h = /^#{1,6}\s+(.+?)\s*#*$/.exec(t);
      if (h && /\.(md|mdx|markdown)$/.test(lower)) push(h[1].replace(/[`*_]/g, ''), 'heading');
      continue;
    }
    if (cat === 'style') {
      const kf = /^@keyframes\s+([\w-]+)/.exec(t);
      if (kf) {
        push(`@keyframes ${kf[1]}`, 'rule');
        continue;
      }
      const m = /^([^{}@/][^{}]*?)\s*\{/.exec(t);
      if (m && !/^(\d+%|from\b|to\b)/.test(m[1])) push(m[1].split(',')[0].trim(), 'rule');
      continue;
    }
    if (/^(\/\/|\/\*|\*|--)/.test(t) || (/^#/.test(t) && ext !== 'cs')) continue; // comments
    const suite = TEST_SUITE.exec(t);
    if (suite) {
      push(suite[2], 'suite');
      continue;
    }
    const tc = TEST_CASE.exec(t);
    if (tc) {
      push(tc[2], 'test');
      continue;
    }
    // Only top-level declarations count: anything indented is a local helper inside another function, not the change's subject.
    if (indent > (/^(java|kt|kts|cs|swift|scala|dart)$/.test(ext) ? 4 : 0)) continue;
    if (jsLike) {
      for (const [re, kind] of JS_DECLS) {
        const m = re.exec(t);
        if (!m) continue;
        const name = m[2];
        const k: SymKind = (kind === 'function' || kind === 'class') && jsx && /^[A-Z]/.test(name) ? 'component' : kind;
        push(name, k, !!m[1]);
        break;
      }
    } else if (ext === 'py') {
      const d = /^(?:async\s+)?def\s+([A-Za-z_]\w*)\s*\(/.exec(t);
      if (d) {
        if (d[1].startsWith('test_')) push(d[1].slice(5).replace(/_/g, ' '), 'test');
        else if (!/^__/.test(d[1])) push(d[1], 'function', !d[1].startsWith('_'));
      } else {
        const c = /^class\s+([A-Za-z_]\w*)/.exec(t);
        if (c) push(c[1], 'class', !c[1].startsWith('_'));
      }
    } else if (ext === 'go') {
      const f = /^func\s+(?:\([^)]*\)\s*)?([A-Za-z_]\w*)\s*[([]/.exec(t);
      if (f) push(f[1], /^Test[A-Z_]/.test(f[1]) ? 'test' : 'function', /^[A-Z]/.test(f[1]));
      const ty = /^type\s+([A-Za-z_]\w*)\s+(?:struct|interface)/.exec(t);
      if (ty) push(ty[1], 'type', /^[A-Z]/.test(ty[1]));
    } else if (ext === 'rs') {
      const f = /^(pub(?:\([^)]*\))?\s+)?(?:async\s+)?fn\s+([A-Za-z_]\w*)/.exec(t);
      if (f) push(f[2], 'function', !!f[1]);
      const ty = /^(pub\s+)?(?:struct|enum|trait)\s+([A-Za-z_]\w*)/.exec(t);
      if (ty) push(ty[2], 'type', !!ty[1]);
    } else if (/^(java|kt|kts|cs|swift|scala|dart)$/.test(ext)) {
      const c = /^(?:[a-z]+\s+)*(?:class|interface|enum|record|struct|object|protocol)\s+([A-Za-z_]\w*)/.exec(t);
      if (c) push(c[1], 'class', /^(public|open)\b/.test(t));
    } else if (ext === 'sql') {
      const s = /^(?:create|alter|drop)\s+(?:or\s+replace\s+)?(?:unique\s+)?(?:table|view|index|function|procedure|trigger)\s+(?:if\s+(?:not\s+)?exists\s+)?["`[]?([\w.]+)/i.exec(t);
      if (s) push(s[1], 'table');
    }
  }
  return out;
}

const normalized = (lines: string[]) => lines.map((l) => l.replace(/\s+/g, '')).filter(Boolean).sort();
const isComment = (l: string) => {
  const t = l.trim();
  return !t || /^(\/\/|\/\*|\*|#|--|<!--|"""|''')/.test(t);
};

interface DepChanges {
  bumps: [string, string, string][];
  adds: [string, string][];
  removes: string[];
  version?: string;
}

const SKIP_KEYS = new Set(['name', 'description', 'main', 'module', 'types', 'license', 'author', 'homepage', 'private', 'type', 'version']);
function readDeps(path: string, added: string[], removed: string[]): DepChanges | null {
  const lower = path.toLowerCase();
  const isReq = /requirements[^/]*\.txt$/.test(lower);
  if (!/package\.json$/.test(lower) && !isReq) return null;
  const rePkg = /^\s*"(@?[\w./-]+)"\s*:\s*"([^"]+)"\s*,?\s*$/;
  const reReq = /^\s*([A-Za-z0-9_.-]+)\s*(?:==|>=|~=|<=|>|<)\s*([\w.*-]+)/;
  const isVersion = (v: string) => /^[~^<>=\s]*\d/.test(v) || /^(latest|next|\*|workspace:|file:|link:|npm:|git\+|github:)/.test(v);
  const parse = (lines: string[]) => {
    const m = new Map<string, string>();
    let version: string | undefined;
    for (const l of lines) {
      const r = isReq ? reReq.exec(l) : rePkg.exec(l);
      if (!r) continue;
      if (!isReq && r[1] === 'version') version = r[2];
      else if (!SKIP_KEYS.has(r[1]) && (isReq || isVersion(r[2]))) m.set(r[1], r[2]);
    }
    return { m, version };
  };
  const a = parse(added);
  const r = parse(removed);
  const out: DepChanges = { bumps: [], adds: [], removes: [], version: a.version };
  for (const [n, v] of a.m) {
    if (r.m.has(n)) {
      if (r.m.get(n) !== v) out.bumps.push([n, r.m.get(n)!, v]);
    } else out.adds.push([n, v]);
  }
  for (const n of r.m.keys()) if (!a.m.has(n)) out.removes.push(n);
  return out.bumps.length || out.adds.length || out.removes.length || out.version ? out : null;
}

// ------------------------------------------------------------------ one analysed file

interface Info {
  f: DraftFile;
  cat: Cat;
  group: 'new' | 'gone' | 'renamed' | 'edit';
  oldPath: string | null;
  added: Sym[];
  removed: Sym[];
  changed: Sym[];
  deps: DepChanges | null;
  hasDiff: boolean;
  formatOnly: boolean;
  commentOnly: boolean;
  fixHits: number;
  perfHits: number;
  guardHits: number;
  catchHits: number;
}

const FIX_WORDS = /\b(fix(?:e[sd])?|bug(?:fix)?|hotfix|regression|crash(?:es|ed)?|typo|workaround|race condition|memory leak|off-by-one|incorrect|broken|wrongly)\b/i;
const PERF_WORDS = /\b(useMemo|useCallback|memoiz\w*|debounce|throttle|cache[sd]?|lazy|requestAnimationFrame|IntersectionObserver|O\(n)\b/i;
const GUARD = /\?\.|\?\?|[!=]==?\s*(?:null|undefined)\b|\bif\s*\(!\w+\)\s*return\b|\bis not None\b|\bis None\b/;
const CATCH = /\bcatch\s*[({]|\.catch\(|\bexcept\b|\brescue\b/;

function analyze(f: DraftFile): Info {
  const cat = categoryOf(f.path);
  const { added, removed } = changedLines(f.diff);
  const sa = extractSymbols(f.path, cat, added);
  const sr = extractSymbols(f.path, cat, removed);
  const ka = new Set(sa.map(symKey));
  const kr = new Set(sr.map(symKey));
  const hasDiff = added.length + removed.length > 0;
  const group: Info['group'] =
    f.kind === 'added' || f.kind === 'untracked' ? 'new' : f.kind === 'deleted' ? 'gone' : f.kind === 'renamed' || f.kind === 'copied' ? 'renamed' : 'edit';
  const oldPath = group === 'renamed' && f.diff && f.diff.oldPath && f.diff.oldPath !== f.path ? f.diff.oldPath : null;
  const na = normalized(added);
  const nr = normalized(removed);
  const codeLike = cat === 'code' || cat === 'test';
  return {
    f,
    cat,
    group,
    oldPath,
    added: sa.filter((s) => !kr.has(symKey(s))),
    removed: sr.filter((s) => !ka.has(symKey(s))),
    changed: sa.filter((s) => kr.has(symKey(s))),
    deps: cat === 'deps' ? readDeps(f.path, added, removed) : null,
    hasDiff,
    formatOnly: group === 'edit' && codeLike && na.length > 0 && na.length === nr.length && na.every((x, i) => x === nr[i]),
    commentOnly: group === 'edit' && codeLike && hasDiff && added.concat(removed).every(isComment),
    fixHits: added.filter((l) => FIX_WORDS.test(l)).length,
    perfHits: added.filter((l) => PERF_WORDS.test(l)).length,
    guardHits: added.filter((l) => GUARD.test(l)).length,
    catchHits: added.filter((l) => CATCH.test(l)).length,
  };
}

// ------------------------------------------------------------------ type, scope, subject

const BRANCH_TYPES: [RegExp, string][] = [
  [/^(fix|bugfix|hotfix|bug)([/_-]|$)/i, 'fix'],
  [/^(feat|feature)([/_-]|$)/i, 'feat'],
  [/^(refactor)([/_-]|$)/i, 'refactor'],
  [/^(perf|performance)([/_-]|$)/i, 'perf'],
  [/^(docs?)([/_-]|$)/i, 'docs'],
  [/^(test|tests)([/_-]|$)/i, 'test'],
  [/^(style)([/_-]|$)/i, 'style'],
  [/^(chore|build|ci)([/_-]|$)/i, 'chore'],
];
/** The commit type a branch is named for ("fix/login", "feature/x"), looking past a leading "user/" or remote name. */
function branchHint(branch: string | null): string | null {
  if (!branch) return null;
  for (const seg of branch.split('/').slice(0, 2).map((_, i, a) => a.slice(i).join('/'))) {
    for (const [re, t] of BRANCH_TYPES) if (re.test(seg)) return t;
  }
  return null;
}

function decideType(infos: Info[], ctx: DraftContext): string {
  const real = infos.filter((i) => !(i.cat === 'deps' && LOCKFILE.test(i.f.path)));
  if (!real.length) return 'chore';
  const only = (c: Cat) => real.every((i) => i.cat === c);
  if (real.every((i) => i.group === 'gone')) return only('docs') ? 'docs' : only('test') ? 'test' : 'chore';
  if (only('docs')) return 'docs';
  if (only('test')) return 'test';
  if (only('style')) return 'style';
  if (real.every((i) => i.cat === 'deps' || i.cat === 'config' || i.cat === 'asset')) return 'chore';

  const code = real.filter((i) => i.cat === 'code');
  const pool = code.length ? code : real;
  // Whitespace-only edits are formatting; comment-only edits are documentation.
  if (pool.every((i) => i.formatOnly)) return 'style';
  if (pool.every((i) => i.commentOnly || i.formatOnly)) return 'docs';
  const hint = branchHint(ctx.branch);
  if (hint) return hint;
  const sum = (pick: (i: Info) => number) => pool.reduce((n, i) => n + pick(i), 0);
  if (sum((i) => i.fixHits) > 0) return 'fix';
  const addedSyms = pool.flatMap((i) => (i.group === 'new' ? i.added : i.added.filter((s) => s.exported || s.kind === 'component')));
  if (sum((i) => i.perfHits) >= 2 && !addedSyms.length) return 'perf';
  const removedSyms = sum((i) => i.removed.length);
  if (pool.some((i) => i.group === 'new') || (addedSyms.length && addedSyms.length >= removedSyms)) return 'feat';
  const add = sum((i) => i.f.add);
  const del = sum((i) => i.f.del);
  if (add + del <= 60 && !addedSyms.length && (sum((i) => i.guardHits) >= 2 || sum((i) => i.catchHits) >= 1)) return 'fix';
  if (real.every((i) => i.group === 'renamed') ) return 'refactor';
  return add > del * 2 && add >= 20 ? 'feat' : 'refactor';
}

/** The shared meaningful folder of the files ("changes" for src/renderer/pages/changes/…); empty when they share none. */
function scopeOf(paths: string[]): string {
  if (!paths.length) return '';
  const dirs = paths.map((p) => dirName(p).split('/').filter(Boolean));
  const common: string[] = [];
  for (let i = 0; ; i++) {
    const seg = dirs[0][i];
    if (!seg || !dirs.every((d) => d[i] === seg)) break;
    common.push(seg);
  }
  const generic = new Set(['src', 'lib', 'app', 'apps', 'packages', 'pkg', 'internal', 'source', 'java', 'kotlin', 'scala', 'test', 'tests', '__tests__']);
  const meaningful = common.filter((s) => !generic.has(s.toLowerCase()));
  const s = (meaningful[meaningful.length - 1] ?? '').toLowerCase().replace(/[^a-z0-9._-]+/g, '-');
  return s.length > 20 ? '' : s;
}

function topicOf(infos: Info[]): string {
  const names = unique(infos.map((i) => topicOfPath(i.f.path)));
  if (names.length === 1) return names[0];
  if (names.length === 2) return `${names[0]} and ${names[1]}`;
  return `${names[0]}, ${names[1]} and ${names.length - 2} more`;
}

function symList(syms: Sym[], max = 3, quote = false): string {
  const q = (s: string) => (quote ? `\`${s}\`` : s);
  const names = syms.map((s) => q(s.name));
  if (names.length <= max) return names.length > 1 ? `${names.slice(0, -1).join(', ')} and ${names[names.length - 1]}` : (names[0] ?? '');
  return `${names.slice(0, max).join(', ')} and ${names.length - max} more`;
}

const topSyms = (syms: Sym[]) => [...syms].sort((a, b) => Number(b.exported) - Number(a.exported) || Number(b.kind === 'component') - Number(a.kind === 'component'));

function depSummary(d: DepChanges): string {
  const parts: string[] = [];
  if (d.bumps.length === 1) parts.push(`bump ${d.bumps[0][0]} to ${d.bumps[0][2]}`);
  else if (d.bumps.length > 1 && d.bumps.length <= 3) parts.push(`bump ${d.bumps.map((b) => b[0]).join(', ').replace(/, ([^,]*)$/, ' and $1')}`);
  else if (d.bumps.length > 3) parts.push('bump dependencies');
  if (d.adds.length === 1) parts.push(`add ${d.adds[0][0]}`);
  else if (d.adds.length > 1) parts.push(`add ${d.adds.length} dependencies`);
  if (d.removes.length === 1) parts.push(`remove ${d.removes[0]}`);
  else if (d.removes.length > 1) parts.push(`remove ${d.removes.length} dependencies`);
  if (!parts.length && d.version) return `bump version to ${d.version}`;
  return parts.join(' and ');
}

function buildSubject(type: string, infos: Info[]): string {
  const real = infos.filter((i) => !(i.cat === 'deps' && LOCKFILE.test(i.f.path)));
  if (!real.length) return infos.length === 1 ? `update ${baseName(infos[0].f.path)}` : 'update lockfiles';
  const topic = topicOf(real);
  const allNew = real.every((i) => i.group === 'new');
  const allGone = real.every((i) => i.group === 'gone');
  const verb = allNew ? 'add' : allGone ? 'remove' : 'update';

  if (allGone) return `remove ${topic}${real[0].cat === 'docs' ? ' docs' : real[0].cat === 'test' ? ' tests' : ''}`;

  const manifests = real.filter((i) => i.cat === 'deps');
  if (manifests.length === real.length) {
    const s = manifests.map((m) => (m.deps ? depSummary(m.deps) : '')).filter(Boolean);
    return s.length ? unique(s).join(' and ') : `update ${topic}`;
  }

  if (type === 'docs' && real.every((i) => i.cat === 'docs')) {
    const headings = real.flatMap((i) => i.added.filter((s) => s.kind === 'heading'));
    if (real.length === 1 && headings.length === 1 && !allNew) return `add ${headings[0].name} section to ${topic}`;
    const bare = /^(readme|changelog|license|contributing)$/.test(topic);
    return `${verb} ${topic}${bare || /docs?$/.test(topic) ? '' : ' docs'}`;
  }
  if (type === 'docs') return `update docs for ${topic}`; // comment-only edits in code

  if (type === 'test') {
    const added = real.flatMap((i) => i.added.filter((s) => s.kind === 'test' || s.kind === 'suite'));
    const gone = real.flatMap((i) => i.removed.filter((s) => s.kind === 'test'));
    const suites = unique(real.flatMap((i) => i.added.filter((s) => s.kind === 'suite').map((s) => s.name)));
    if (allNew || (added.length && added.length >= gone.length)) return `add tests for ${suites.length === 1 ? suites[0] : topic}`;
    return gone.length > added.length ? `remove ${topic} tests` : `update ${topic} tests`;
  }

  if (type === 'style') {
    if (real.every((i) => i.cat === 'style')) {
      const rules = real.flatMap((i) => i.added.filter((s) => s.kind === 'rule'));
      const t = /styles?$/.test(topic) ? topic : `${topic} styles`;
      return rules.length === 1 && real.length === 1 && !allNew ? `style ${rules[0].name}` : `${verb} ${t}`;
    }
    return `format ${topic}`;
  }

  if (type === 'fix') return `fix ${topic}`;
  if (type === 'perf') return `improve ${topic} performance`;

  if (type === 'feat') {
    const syms = topSyms(real.flatMap((i) => i.added.filter((s) => s.kind !== 'test' && s.kind !== 'suite' && s.kind !== 'heading' && s.kind !== 'rule')));
    if (syms.length === 1) {
      const s = syms[0];
      const tag = s.kind === 'component' ? ' component' : s.kind === 'type' ? ' type' : '';
      return humanize(s.name) === topic ? `add ${s.name}${tag}` : `add ${s.name}${tag} to ${topic}`;
    }
    if (syms.length > 1 && syms.length <= 4) return `add ${symList(syms)} to ${topic}`;
    if (syms.length > 4) {
      // A big change is named by the files it adds, not by a long run of identifiers.
      const fresh = real.filter((i) => i.group === 'new');
      return fresh.length ? `add ${topicOf(fresh)}` : `extend ${topic}`;
    }
    return allNew ? `add ${topic}` : `extend ${topic}`;
  }

  if (type === 'refactor') {
    if (real.length === 1 && real[0].group === 'renamed') {
      const i = real[0];
      if (i.oldPath) return dirName(i.oldPath) === dirName(i.f.path) ? `rename ${baseName(i.oldPath)} to ${baseName(i.f.path)}` : `move ${baseName(i.oldPath)} to ${dirName(i.f.path) || 'the root'}`;
    }
    const gone = real.flatMap((i) => i.removed);
    const added = real.flatMap((i) => i.added);
    if (gone.length === 1 && added.length === 1 && gone[0].kind === added[0].kind) return `rename ${gone[0].name} to ${added[0].name}`;
    if (gone.length && !added.length) return `remove ${symList(gone)} from ${topic}`;
    return `refactor ${topic}`;
  }

  // chore: configuration, assets, dependencies, mixed housekeeping
  if (real.every((i) => i.cat === 'config')) return /config|ignore|rc$/.test(topic) ? `${verb} ${topic}` : `${verb} ${topic} config`;
  if (real.every((i) => i.cat === 'asset')) return `${verb} ${topic} assets`;
  return `${verb} ${topic}`;
}

/** The subject cut at a word so that "type(scope): subject" stays within 72 characters. */
function fit(subject: string, budget: number): string {
  if (subject.length <= budget) return subject;
  const cut = subject.slice(0, budget).replace(/\s+\S*$/, '');
  return cut.replace(/[\s,]+(and|to|for|in|of|the|a)$/i, '').replace(/[\s,]+$/, '') || subject.slice(0, budget);
}

// ------------------------------------------------------------------ description

function refsFromBranch(branch: string | null): string {
  if (!branch) return '';
  const jira = /\b([A-Z][A-Z0-9]{1,9}-\d{1,6})\b/.exec(branch);
  if (jira) return `Refs ${jira[1]}`;
  const gh = /#(\d{1,6})\b/.exec(branch) ?? /(?:^|[/_-])(?:issues?|gh|bug|fix(?:es)?|feat(?:ure)?)[-_/]?(\d{1,6})(?=$|[-_/])/i.exec(branch);
  return gh ? `Refs #${gh[1]}` : '';
}

function listOrCount(items: string[], max = 3): string {
  return items.length <= max ? items.join(', ') : `${items.slice(0, max).join(', ')} and ${items.length - max} more`;
}

function describe(i: Info, name: string): string {
  const counts = i.f.add || i.f.del ? ` (+${i.f.add} −${i.f.del})` : '';
  if (i.cat === 'deps' && LOCKFILE.test(i.f.path)) return `Refresh ${name}${counts}`;
  if (i.deps) {
    const d = i.deps;
    const bits = [
      ...d.bumps.map((b) => `bump ${b[0]} ${b[1]} → ${b[2]}`),
      ...d.adds.map((a) => `add ${a[0]} ${a[1]}`),
      ...d.removes.map((r) => `remove ${r}`),
      ...(d.version ? [`set version ${d.version}`] : []),
    ];
    return `${name}: ${listOrCount(bits, 4)}`;
  }
  if (i.group === 'gone') return `Remove ${name}`;
  if (i.group === 'renamed') {
    const from = i.oldPath ? baseName(i.oldPath) : null;
    const edited = i.f.add || i.f.del ? ` and edit${counts}` : '';
    return from && from !== name ? `Rename ${from} → ${name}${edited}` : `Move ${name}${edited}`;
  }

  const parts: string[] = [];
  const quote = (syms: Sym[]) => symList(topSyms(syms), 3, true);
  const shortSel = (s: string) => {
    const t = s.replace(/^:root\[data-theme=['"](\w+)['"]\]\s*/, '$1 theme: ');
    return t.length > 38 ? `${t.slice(0, 37)}…` : t;
  };
  const rules = (syms: Sym[]) => {
    const names = syms.filter((s) => s.kind === 'rule').map((s) => shortSel(s.name));
    return names.length <= 3 ? listOrCount(names, 3) : `${names.length} rules, including ${names.slice(0, 2).join(', ')}`;
  };
  if (i.cat === 'style') {
    const added = i.added.filter((s) => s.kind === 'rule');
    const changed = i.changed.filter((s) => s.kind === 'rule');
    const gone = i.removed.filter((s) => s.kind === 'rule');
    if (added.length) parts.push(`add ${rules(added)}`);
    if (changed.length) parts.push(`adjust ${rules(changed)}`);
    if (gone.length) parts.push(`remove ${rules(gone)}`);
  } else if (i.cat === 'docs') {
    const h = i.added.filter((s) => s.kind === 'heading').map((s) => `“${s.name}”`);
    if (h.length) parts.push(`add ${h.length > 1 ? 'sections' : 'section'} ${listOrCount(h, 3)}`);
  } else {
    const tests = i.added.filter((s) => s.kind === 'test' || s.kind === 'suite');
    const rest = (syms: Sym[]) => syms.filter((s) => s.kind !== 'test' && s.kind !== 'suite');
    if (rest(i.added).length) parts.push(`add ${quote(rest(i.added))}`);
    if (rest(i.changed).length) parts.push(`update ${quote(rest(i.changed))}`);
    if (rest(i.removed).length) parts.push(`remove ${quote(rest(i.removed))}`);
    if (tests.length) parts.push(`add ${tests.length > 1 ? `${tests.length} tests` : 'a test'}: ${listOrCount(tests.map((t) => `“${t.name}”`), 2)}`);
    // Observations about an edit, never about a brand-new file (where they would be true of almost anything).
    if (i.group === 'edit' && i.guardHits >= 3) parts.push('add null-safe handling');
    if (i.group === 'edit' && i.catchHits >= 1) parts.push('add error handling');
  }

  if (i.group === 'new') return parts.length ? `Add ${name} with ${parts.map((p) => p.replace(/^add /, '')).join(', ')}` : `Add ${name}${counts}`;
  return parts.length ? `${name}: ${parts.join('; ')}` : `Update ${name}${counts}`;
}

function buildBody(infos: Info[], ctx: DraftContext): string {
  const bases = infos.map((i) => baseName(i.f.path));
  const label = (i: Info) => (bases.filter((b) => b === baseName(i.f.path)).length > 1 ? i.f.path : baseName(i.f.path));
  const order = [...infos].sort((a, b) => Number(b.cat === 'code') - Number(a.cat === 'code') || b.f.add + b.f.del - (a.f.add + a.f.del));
  const MAX = 8;
  const shown = order.slice(0, MAX);
  const lines = shown.map((i) => `- ${describe(i, label(i))}`);
  const rest = order.slice(MAX);
  if (rest.length) lines.push(`- …and ${rest.length} more file${rest.length === 1 ? '' : 's'} (+${rest.reduce((n, i) => n + i.f.add, 0)} −${rest.reduce((n, i) => n + i.f.del, 0)})`);
  const refs = refsFromBranch(ctx.branch);
  return refs ? `${lines.join('\n')}\n\n${refs}` : lines.join('\n');
}

// ------------------------------------------------------------------ entry point

/** Builds a commit type, scope, summary and description from the staged files and their diffs. */
export function buildDraft(files: DraftFile[], ctx: DraftContext = { branch: null }): Draft {
  if (!files.length) return { type: 'chore', scope: '', subject: '', body: '' };
  const infos = files.map(analyze);
  const type = decideType(infos, ctx);
  let scope = scopeOf(files.map((f) => f.path));
  // A scope that only repeats the summary's topic adds nothing.
  const subjectFull = buildSubject(type, infos);
  if (scope && humanize(scope) === subjectFull.replace(/^(add|update|fix|remove|refactor|format|extend)\s+/, '')) scope = '';
  const prefix = `${type}${scope ? `(${scope})` : ''}: `;
  const subject = fit(subjectFull, Math.max(20, 72 - prefix.length));
  return { type, scope, subject, body: buildBody(infos, ctx) };
}
