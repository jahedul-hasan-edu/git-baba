import { PR_STATE_QUERY, getPrState, setPrState, usePrState } from '../../services/prNav';
import { useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import type { GhRepoContext, PrListItem, PrListSource, RepoMetadata } from '../../../shared/github';
import { getQualifier, QUALIFIERS, setQualifier, setState, stateOf } from '../../../shared/prQuery';
import { ErrorPanel } from '../../components/ErrorPanel';
import { relTime, Skeleton, useGh } from '../../components/github/common';
import { call } from '../../services/api';

const DEFAULT_QUERY = 'is:pr is:open';

const SORTS: [string, string][] = [
  ['created-desc', 'Newest'],
  ['created-asc', 'Oldest'],
  ['updated-desc', 'Recently updated'],
  ['updated-asc', 'Least recently updated'],
  ['comments-desc', 'Most commented'],
  ['comments-asc', 'Least commented'],
  ['reactions-+1-desc', 'Most 👍 reactions'],
];

interface Props {
  repoId: string;
  ctx: GhRepoContext;
  metadata: RepoMetadata | null;
  onOpen: (n: number) => void;
  onCreate: () => void;
}

export function PrList({ repoId, ctx, metadata, onOpen, onCreate }: Props) {
  const [query, setQuery] = useState(() => PR_STATE_QUERY[getPrState()]);
  const [input, setInput] = useState(() => `${PR_STATE_QUERY[getPrState()]} `);
  const [progress, setProgress] = useState<Progress | null>('review');
  const skipSync = useRef(false);
  const [sel, setSel] = useState(-1);
  const [extra, setExtra] = useState<PrListItem[]>([]);
  const [cursor, setCursor] = useState<string | null>(null);
  const [hasMore, setHasMore] = useState(false);
  const [loadingMore, setLoadingMore] = useState(false);
  const [caret, setCaret] = useState(0);
  const [focused, setFocused] = useState(false);
  const [active, setActive] = useState(0);
  const box = useRef<HTMLInputElement>(null);
  // People seen in results, so bots like dependabot can be picked as authors too.
  const [seen, setSeen] = useState<Map<string, boolean>>(new Map());

  const apply = (q: string) => {
    const clean = q.replace(/\s+/g, ' ').trim() || DEFAULT_QUERY;
    setQuery(clean);
    setInput(`${clean} `);
  };

  // The sidebar's All / Open / Merged / Closed sets the list's state filter.
  const prState = usePrState();
  const firstState = useRef(true);
  useEffect(() => {
    if (firstState.current) return void (firstState.current = false);
    if (skipSync.current) return void (skipSync.current = false);
    setProgress(prState === 'open' ? 'review' : null);
    apply(PR_STATE_QUERY[prState]);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [prState]);

  useEffect(() => {
    const t = setTimeout(() => {
      const clean = input.replace(/\s+/g, ' ').trim();
      if (clean && clean !== query && !/(^|\s)-?[a-z-]+:$/i.test(clean)) setQuery(clean);
    }, 450);
    return () => clearTimeout(t);
  }, [input, query]);

  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement).tagName;
      if (e.key === '/' && tag !== 'INPUT' && tag !== 'TEXTAREA') {
        e.preventDefault();
        box.current?.focus();
      }
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);

  const list = useGh(() => call('gh:prList', { repoId, query: { state: 'all', sort: 'best-match', raw: query } }), [repoId, query]);

  useEffect(() => {
    setExtra([]);
    setCursor(list.data?.endCursor ?? null);
    setHasMore(!!list.data?.hasNextPage);
    if (list.data)
      setSeen((m) => {
        const n = new Map(m);
        for (const p of list.data!.items) if (p.author?.login) n.set(p.author.login, !!p.authorIsBot);
        return n;
      });
  }, [list.data]);

  const loadMore = async () => {
    if (!cursor) return;
    setLoadingMore(true);
    try {
      const r = await call('gh:prList', { repoId, query: { state: 'all', sort: 'best-match', raw: query, after: cursor, source: (list.data?.source ?? 'search') as PrListSource } });
      setExtra((e) => [...e, ...r.items]);
      setCursor(r.endCursor);
      setHasMore(r.hasNextPage);
    } finally {
      setLoadingMore(false);
    }
  };

  // ---- people for Author / Reviews ----
  const people = useMemo(() => {
    const m = new Map<string, boolean>(seen);
    for (const u of metadata?.assignableUsers ?? []) if (!m.has(u.login)) m.set(u.login, false);
    if (ctx.account && !m.has(ctx.account)) m.set(ctx.account, false);
    return [...m.entries()].sort((a, b) => Number(a[1]) - Number(b[1]) || a[0].localeCompare(b[0]));
  }, [seen, metadata, ctx.account]);
  const asAuthor = (login: string, bot: boolean) => (bot ? `app/${login.replace(/\[bot\]$/, '')}` : login);

  // ---- search autocomplete ----
  const valuesFor = (key: string): string[] => {
    if (key === 'author') return ['@me', ...people.map(([l, b]) => asAuthor(l, b))];
    if (['assignee', 'review-requested', 'reviewed-by', 'mentions', 'commenter', 'involves'].includes(key)) return ['@me', ...people.filter(([, b]) => !b).map(([l]) => l)];
    if (key === 'label') return (metadata?.labels ?? []).map((l) => l.name);
    if (key === 'milestone') return (metadata?.milestones ?? []).map((m) => m.title);
    if (key === 'base' || key === 'head') return metadata?.branches ?? [];
    return QUALIFIERS.find((q) => q.key === key)?.values ?? [];
  };
  const before = input.slice(0, caret);
  const segStart = before.search(/\S*$/);
  const segment = before.slice(segStart);
  const suggestions = useMemo((): { insert: string; label: string; hint?: string }[] => {
    if (!focused) return [];
    const neg = segment.startsWith('-') ? '-' : '';
    const seg = segment.slice(neg.length);
    const colon = seg.indexOf(':');
    if (colon > 0) {
      const key = seg.slice(0, colon).toLowerCase();
      const partial = seg.slice(colon + 1).replace(/^"/, '').toLowerCase();
      return valuesFor(key)
        .filter((v) => v.toLowerCase().includes(partial))
        .slice(0, 8)
        .map((v) => ({ insert: `${neg}${key}:${/\s/.test(v) ? `"${v}"` : v} `, label: `${key}:${v}` }));
    }
    if (!seg) return [];
    return QUALIFIERS.filter((q) => q.key.startsWith(seg.toLowerCase()))
      .slice(0, 8)
      .map((q) => ({ insert: `${neg}${q.key}:`, label: `${q.key}:`, hint: q.hint }));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [segment, focused, people, metadata]);
  useEffect(() => setActive(0), [segment]);

  const accept = (insert: string) => {
    const next = input.slice(0, segStart) + insert + input.slice(caret).replace(/^\S*/, '');
    setInput(next);
    const pos = segStart + insert.length;
    requestAnimationFrame(() => {
      box.current?.setSelectionRange(pos, pos);
      setCaret(pos);
    });
    if (insert.endsWith(' ')) apply(next);
  };

  // ---- filters ----
  const state = stateOf(query);
  const sort = getQualifier(query, 'sort');
  // Always in the chosen order (default newest first), also across pages loaded with "more".
  const items = useMemo(() => {
    const all = [...(list.data?.items ?? []), ...extra];
    const s = sort ?? 'created-desc';
    const field = s.startsWith('created') ? 'createdAt' : s.startsWith('updated') ? 'updatedAt' : null;
    if (!field) return all;
    const dir = s.endsWith('-asc') ? 1 : -1;
    return all.sort((a, b) => dir * (new Date(a[field]).getTime() - new Date(b[field]).getTime()));
  }, [list.data, extra, sort]);
  const counts = list.data?.counts ?? null;

  // Progress: where each open pull request stands (a filter over the loaded list).
  const progressCounts = useMemo(() => {
    const m = new Map<Progress, number>();
    for (const p of items) {
      const k = progressOf(p);
      if (k) m.set(k, (m.get(k) ?? 0) + 1);
    }
    return m;
  }, [items]);
  const shown = useMemo(() => {
    // "Closed" means closed without merging (some searches still return merged ones).
    const base = state === 'closed' ? items.filter((p) => p.state === 'CLOSED') : items;
    return progress ? base.filter((p) => progressOf(p) === progress) : base;
  }, [items, progress, state]);
  const isDefault = query === DEFAULT_QUERY && progress === 'review';
  const reset = () => {
    setProgress('review');
    skipSync.current = true;
    setPrState('open');
    apply(DEFAULT_QUERY);
  };
  // Status picked here also highlights it in the sidebar, keeping the other filters in the query.
  const pickStatus = (s: 'open' | 'merged' | 'closed' | 'all') => {
    skipSync.current = true;
    setPrState(s);
    apply(setState(query, s));
  };

  useEffect(() => setSel(-1), [query, progress]);
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      const tag = (e.target as HTMLElement).tagName;
      if (tag === 'INPUT' || tag === 'TEXTAREA' || e.ctrlKey || e.metaKey || e.altKey) return;
      if (e.key === 'j' || e.key === 'k') {
        e.preventDefault();
        setSel((s) => Math.max(0, Math.min(shown.length - 1, s + (e.key === 'j' ? 1 : -1))));
      } else if (e.key === 'Enter' && sel >= 0 && shown[sel]) onOpen(shown[sel].number);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, [shown, sel, onOpen]);
  useEffect(() => {
    if (sel >= 0) document.querySelector(`[data-pr-idx="${sel}"]`)?.scrollIntoView({ block: 'nearest' });
  }, [sel]);

  const total = list.data?.total ?? 0;
  const STATUS: ['open' | 'merged' | 'closed' | 'all', string, number | undefined][] = [
    ['open', 'Open', counts?.open],
    ['merged', 'Merged', counts?.merged],
    ['closed', 'Closed', counts?.closed],
    ['all', 'All', counts ? counts.open + counts.closed + counts.merged : undefined],
  ];

  return (
    <div className="content pr-page prd2">
      <header className="prd2-head">
        <div className="prd2-title">
          <h1>Pull requests</h1>
          <div className="prd2-sub">
            {ctx.name}
            {list.data && <> · showing {shown.length} of {total.toLocaleString()}</>}
          </div>
        </div>
        <span className="spacer" />
        <div className="prd2-search">
          <svg width="14" height="14" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" aria-hidden>
            <circle cx="7" cy="7" r="4.5" />
            <path d="M10.5 10.5 14 14" />
          </svg>
          <input
            ref={box}
            value={input}
            spellCheck={false}
            onChange={(e) => {
              setInput(e.target.value);
              setCaret(e.target.selectionStart ?? e.target.value.length);
            }}
            onSelect={(e) => setCaret(e.currentTarget.selectionStart ?? 0)}
            onFocus={() => setFocused(true)}
            onBlur={() => setTimeout(() => setFocused(false), 150)}
            onKeyDown={(e) => {
              if (suggestions.length && (e.key === 'ArrowDown' || e.key === 'ArrowUp')) {
                e.preventDefault();
                setActive((a) => (a + (e.key === 'ArrowDown' ? 1 : -1) + suggestions.length) % suggestions.length);
              } else if (suggestions.length && (e.key === 'Tab' || (e.key === 'Enter' && segment))) {
                e.preventDefault();
                accept(suggestions[active].insert);
              } else if (e.key === 'Enter') apply(input);
              else if (e.key === 'Escape') box.current?.blur();
            }}
            placeholder="Search pull requests"
            title="Same syntax as github.com, e.g. author:@me review:required fix"
          />
          <kbd title="Press / to search">/</kbd>
          {suggestions.length > 0 && (
            <div className="qs-menu pop-in">
              {suggestions.map((s, i) => (
                <div key={s.label} className={`qs-item ${i === active ? 'on' : ''}`} onMouseDown={(e) => e.preventDefault()} onClick={() => accept(s.insert)} onMouseEnter={() => setActive(i)}>
                  <span className="mono">{s.label}</span>
                  {s.hint && <span className="small muted">{s.hint}</span>}
                </div>
              ))}
            </div>
          )}
        </div>
        <button className="prd2-new" onClick={onCreate} disabled={!ctx.permissions.canTriage && ctx.permissions.level === 'NONE'}>
          + New
        </button>
      </header>

      <div className="prd2-bar">
        <Pill label="Status" value={STATUS.find(([s]) => s === state)?.[1] ?? 'Open'} tone={state}>
          {(close) =>
            STATUS.map(([s, label, n]) => (
              <PillItem key={s} on={state === s} tone={s} count={n} onClick={() => (pickStatus(s), close())}>
                {label}
              </PillItem>
            ))
          }
        </Pill>
        <Pill label="Progress" value={progress ? PROGRESS[progress] : null} tone={progress ?? undefined}>
          {(close) => (
            <>
              {(Object.keys(PROGRESS) as Progress[]).map((k) => (
                <PillItem key={k} on={progress === k} tone={k} count={progressCounts.get(k) ?? 0} onClick={() => (setProgress(k), close())}>
                  {PROGRESS[k]}
                </PillItem>
              ))}
              <div className="prd2-sep" />
              <PillItem on={!progress} onClick={() => (setProgress(null), close())}>
                Any progress
              </PillItem>
            </>
          )}
        </Pill>
        {!isDefault && (
          <button className="prd2-reset" onClick={reset}>
            Reset
          </button>
        )}
        <span className="spacer" />
        <Pill label="Sort:" value={SORTS.find(([v]) => v === (sort ?? 'created-desc'))?.[1] ?? 'Newest'} plain alignRight>
          {(close) =>
            SORTS.map(([v, l]) => (
              <PillItem key={v} on={(sort ?? 'created-desc') === v} onClick={() => (apply(setQualifier(query, 'sort', v === 'created-desc' ? null : v)), close())}>
                {l}
              </PillItem>
            ))
          }
        </Pill>
      </div>

      {list.error && (
        <div style={{ padding: 12 }}>
          <ErrorPanel error={list.error} onAction={() => void list.reload()} available={['retry']} />
        </div>
      )}
      {list.data?.notice && items.length > 0 && <div className="small muted prx-notice">{list.data.notice}</div>}

      <div className="prd2-list">
        {list.loading && !list.data && <Skeleton kind="pr" rows={6} label="Loading pull requests" />}
        {!list.loading && list.data && shown.length === 0 && (
          <div className="empty prx-empty">
            <div className="empty-art">⇄</div>
            <h3>{isDefault ? 'No open pull requests' : 'Nothing matches these filters'}</h3>
            {!isDefault && (
              <button className="btn sm" onClick={reset}>
                Reset filters
              </button>
            )}
          </div>
        )}
        {shown.map((pr, i) => (
          <PrRow
            key={pr.id}
            pr={pr}
            idx={i}
            selected={i === sel}
            delay={Math.min(i, 20) * 14}
            onOpen={() => onOpen(pr.number)}
            onAuthor={(l, bot) => apply(setQualifier(query, 'author', asAuthor(l, bot)))}
          />
        ))}
        {hasMore && (
          <button className="btn block prx-more" onClick={loadMore} disabled={loadingMore}>
            {loadingMore ? 'Loading…' : `Load more · ${items.length} of ${total.toLocaleString()}`}
          </button>
        )}
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Progress and rows
// ---------------------------------------------------------------------------

type Progress = 'review' | 'blocked' | 'approved' | 'changes';
const PROGRESS: Record<Progress, string> = {
  review: 'Needs review',
  blocked: 'Blocked',
  approved: 'Approved',
  changes: 'Changes requested',
};

const failing = (c: string | null | undefined) => c === 'FAILURE' || c === 'ERROR';

/** Where an open pull request stands; merged and closed ones have no progress. */
function progressOf(p: PrListItem): Progress | null {
  if (p.state !== 'OPEN') return null;
  if (p.reviewDecision === 'CHANGES_REQUESTED') return 'changes';
  if (p.mergeable === 'CONFLICTING' || failing(p.checks)) return 'blocked';
  if (p.reviewDecision === 'APPROVED') return 'approved';
  return 'review';
}

function PrRow({ pr, idx, selected, delay, onOpen, onAuthor }: { pr: PrListItem; idx: number; selected: boolean; delay: number; onOpen: () => void; onAuthor: (login: string, bot: boolean) => void }) {
  const who = pr.author?.login ?? 'ghost';
  const kind = pr.state === 'MERGED' ? 'merged' : pr.state === 'CLOSED' ? 'closed' : pr.isDraft ? 'draft' : 'open';
  const prog = progressOf(pr);
  const tone = prog ?? kind;
  const badge = prog ? PROGRESS[prog] : kind === 'merged' ? 'Merged' : 'Closed';
  const reviewers = pr.reviewers.filter((r) => r.login !== who);
  const approved = reviewers.filter((r) => r.state === 'APPROVED').length;
  return (
    <div className={`prd2-row t-${tone} ${selected ? 'sel' : ''}`} data-pr-idx={idx} style={{ animationDelay: `${delay}ms` }} onClick={onOpen}>
      <span className={`prd2-ico ${kind}`} aria-hidden>
        <svg width="16" height="16" viewBox="0 0 16 16" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round">
          <circle cx="4" cy="3.5" r="1.6" />
          <circle cx="4" cy="12.5" r="1.6" />
          <circle cx="12" cy="12.5" r="1.6" />
          <path d="M4 5.1v5.8M12 10.9V6.5a2 2 0 0 0-2-2H7.5M9 3 7.5 4.5 9 6" />
        </svg>
      </span>
      <div className="prd2-main">
        <div className="prd2-t">
          <span className="prd2-title-text">{pr.title}</span>
          <span className="prd2-num">#{pr.number}</span>
          {kind === 'draft' && <span className="prd2-tag">draft</span>}
        </div>
        <div className="prd2-meta">
          <span className="prd2-ref" title={pr.headRefName}>
            {pr.headRefName}
          </span>
          <span className="prd2-arrow">→</span>
          <span className="prd2-ref base">{pr.baseRefName}</span>
          <a
            className="prd2-who"
            onClick={(e) => {
              e.stopPropagation();
              onAuthor(who, !!pr.authorIsBot);
            }}
            title={`Show pull requests by ${who}`}
          >
            <Face login={who} size={18} />
            {who}
          </a>
          <span className="prd2-dot">·</span>
          <span title={`Updated ${new Date(pr.updatedAt).toLocaleString()}`}>{relTime(pr.updatedAt)}</span>
          {pr.comments > 0 && (
            <>
              <span className="prd2-dot">·</span>
              <span>💬 {pr.comments}</span>
            </>
          )}
        </div>
      </div>
      <div className="prd2-side">
        <span className={`prd2-badge t-${tone}`}>
          <i />
          {badge}
        </span>
        {reviewers.length > 0 && (
          <span className="prd2-approvals">
            <span>
              {approved} of {reviewers.length} approved
            </span>
            <span className="prd2-faces" title={reviewers.map((r) => `${r.login}: ${r.state.toLowerCase().replace('_', ' ')}`).join('\n')}>
              {reviewers.slice(0, 3).map((r) => (
                <span key={r.login} className={`prd2-face ${r.state.toLowerCase()}`}>
                  <Face login={r.login} size={20} />
                </span>
              ))}
              {reviewers.length > 3 && <span className="prd2-face more">+{reviewers.length - 3}</span>}
            </span>
          </span>
        )}
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Dropdown pills
// ---------------------------------------------------------------------------

function Pill({ label, value, tone, plain, alignRight, children }: { label: string; value: string | null; tone?: string; plain?: boolean; alignRight?: boolean; children: (close: () => void) => ReactNode }) {
  const [open, setOpen] = useState(false);
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    if (!open) return;
    const down = (e: MouseEvent) => !ref.current?.contains(e.target as Node) && setOpen(false);
    const key = (e: KeyboardEvent) => e.key === 'Escape' && setOpen(false);
    window.addEventListener('mousedown', down);
    window.addEventListener('keydown', key);
    return () => {
      window.removeEventListener('mousedown', down);
      window.removeEventListener('keydown', key);
    };
  }, [open]);
  return (
    <div className="prd2-pill-wrap" ref={ref}>
      <button className={`prd2-pill ${plain ? 'plain' : ''} ${value ? 'set' : ''} ${open ? 'open' : ''}`} onClick={() => setOpen((o) => !o)} aria-haspopup="menu" aria-expanded={open}>
        <span className="prd2-pill-k">{label}</span>
        {value ? (
          <>
            {!plain && <i className={`prd2-tone t-${tone ?? ''}`} />}
            <strong>{value}</strong>
          </>
        ) : (
          <span className="prd2-pill-any">Any</span>
        )}
        {!plain && (
          <svg width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
            <path d="M2.5 3.8 5 6.3l2.5-2.5" />
          </svg>
        )}
      </button>
      {open && (
        <div className={`prd2-pop pop-in ${alignRight ? 'right' : ''}`} role="menu">
          {children(() => setOpen(false))}
        </div>
      )}
    </div>
  );
}

function PillItem({ on, tone, count, onClick, children }: { on?: boolean; tone?: string; count?: number; onClick: () => void; children: ReactNode }) {
  return (
    <button className={`prd2-item ${on ? 'on' : ''}`} role="menuitemradio" aria-checked={!!on} onClick={onClick}>
      <span className="prd2-check">{on ? '✓' : ''}</span>
      {tone && <i className={`prd2-tone t-${tone}`} />}
      <span className="prd2-item-l">{children}</span>
      {count !== undefined && <span className="prd2-item-n">{count}</span>}
    </button>
  );
}

/** A small, calm avatar: one initial on a soft tint of the person's colour. */
function Face({ login, size = 20 }: { login: string; size?: number }) {
  const name = login.replace(/\[bot\]$/, '');
  let h = 0;
  for (const ch of name) h = (h * 31 + ch.charCodeAt(0)) % 360;
  return (
    <span className="prd2-av" style={{ width: size, height: size, fontSize: Math.round(size * 0.5), color: `hsl(${h} 70% 78%)`, background: `hsl(${h} 35% 26%)` }} title={login}>
      {(name[0] ?? '?').toUpperCase()}
    </span>
  );
}
