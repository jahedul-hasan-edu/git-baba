import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import type { AppNotification, NotificationFeed, NotificationKind } from '../../shared/types';
import { call, onNotify } from '../services/api';
import { relTime } from './github/common';
import { Hourglass } from './Hourglass';
import { ProviderMono } from './ProviderMono';
import { providerInfo, type ProviderId } from '../../shared/providers';
import { useAllAccounts } from '../hooks/useAllAccounts';
import { useTopLayer } from './ui/useTopLayer';
import { EmptyState } from './ui/EmptyState';
import { Badge } from './ui/Badge';
import { Switch } from './ui/Switch';
import { Avatar } from './ui/Avatar';
import { BabaMini } from './ui/Baba';
import { Icon } from './ui/Icon';

/** Items loaded per step (the feed itself carries the first page). */
const PAGE = 5;

type Filter = 'all' | 'code' | 'prs' | 'comments' | 'actions' | 'branches';

const FILTERS: { id: Filter; label: string; kinds: NotificationKind[] }[] = [
  { id: 'all', label: 'All', kinds: [] },
  { id: 'code', label: 'Pushes', kinds: ['push', 'worktree'] },
  { id: 'prs', label: 'Pull requests', kinds: ['pr', 'review'] },
  { id: 'comments', label: 'Comments', kinds: ['comment', 'issue'] },
  { id: 'actions', label: 'Actions', kinds: ['workflow'] },
  { id: 'branches', label: 'Branches & tags', kinds: ['branch-create', 'branch-delete', 'tag', 'release', 'repo'] },
];

const KIND_ICON: Record<NotificationKind, ReactNode> = {
  push: <Icon name="up" />,
  'branch-create': <Icon name="branch" />,
  'branch-delete': <Icon name="branch" />,
  tag: <Icon name="tag" />,
  pr: <Icon name="pr" />,
  review: <Icon name="ok" />,
  comment: <Icon name="comment" />,
  issue: <Icon name="issue" />,
  workflow: <Icon name="play" />,
  release: <Icon name="rocket" />,
  worktree: <Icon name="folders" />,
  repo: <Icon name="folder" />,
};

/**
 * The bell in the header: a live count of new activity on the active account's repositories, and a panel
 * that lists it. Opening the panel marks everything as read; items opened as new keep a "new" marker until
 * the panel closes, so nothing disappears while you read. Items are for reading — not links.
 */
export function NotificationBell() {
  const [feed, setFeed] = useState<NotificationFeed | null>(null);
  // Every account across providers feeds the bell; the header shows which providers and how many accounts.
  const { all: everyAccount } = useAllAccounts();
  const accountCount = everyAccount.length;
  const providers = useMemo(() => [...new Set(everyAccount.map((a) => a.provider))] as ProviderId[], [everyAccount]);
  const [open, setOpen] = useState(false);
  const [fresh, setFresh] = useState<Set<string>>(new Set());
  const [filter, setFilter] = useState<Filter>('all');
  const [ring, setRing] = useState(0);
  const [showPrefs, setShowPrefs] = useState(false);
  const [refreshing, setRefreshing] = useState(false);
  const lastUnread = useRef(0);
  const ref = useRef<HTMLDivElement>(null);

  const apply = useCallback((f: NotificationFeed) => {
    if (f.unread > lastUnread.current) setRing((r) => r + 1);
    lastUnread.current = f.unread;
    setFeed(f);
  }, []);

  useEffect(() => {
    void call('notify:feed').then(apply).catch(() => undefined);
    return onNotify((e) => {
      if (e.type === 'feed') apply(e.feed);
      else if (e.type === 'open') openPanel();
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [apply]);

  const openPanel = async () => {
    setOpen(true);
    setShowPrefs(false);
    const current = feed ?? (await call('notify:feed').catch(() => null));
    if (current?.unread) {
      setFresh(new Set(current.items.filter((n) => !n.read).map((n) => n.id)));
      lastUnread.current = 0;
      void call('notify:markAllRead').then(setFeed).catch(() => undefined);
    }
    setRefreshing(true);
    void call('notify:refresh')
      .then(apply)
      .catch(() => undefined)
      .finally(() => setRefreshing(false));
  };

  const close = useCallback(() => {
    setOpen(false);
    setFresh(new Set());
    // Anything that arrived while the panel was open has been seen.
    if (lastUnread.current) void call('notify:markAllRead').then(setFeed).catch(() => undefined);
    lastUnread.current = 0;
  }, []);

  useTopLayer(open, close, ref);

  // New items arriving while the panel is open are shown as new, too.
  useEffect(() => {
    if (!open || !feed) return;
    const unread = feed.items.filter((n) => !n.read);
    if (unread.length) setFresh((s) => new Set([...s, ...unread.map((n) => n.id)]));
  }, [open, feed]);

  // Only a page of items is loaded at a time: the newest come with the feed, older ones on demand.
  const [list, setList] = useState<AppNotification[]>([]);
  const [listTotal, setListTotal] = useState(0);
  const [more, setMore] = useState(false);
  const loaded = useRef(PAGE);
  const kindsOf = (id: Filter) => FILTERS.find((x) => x.id === id)!.kinds;
  useEffect(() => {
    loaded.current = PAGE;
  }, [filter]);
  useEffect(() => {
    if (!feed) return;
    if (filter === 'all' && loaded.current <= PAGE) {
      setList(feed.items);
      setListTotal(feed.total);
      return;
    }
    let live = true;
    void call('notify:page', { kinds: kindsOf(filter), offset: 0, limit: Math.max(PAGE, loaded.current) })
      .then((r) => {
        if (!live) return;
        setList(r.items);
        setListTotal(r.total);
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
  }, [feed, filter]);
  const loadMore = async () => {
    setMore(true);
    try {
      const r = await call('notify:page', { kinds: kindsOf(filter), offset: list.length, limit: PAGE });
      const seen = new Set(list.map((n) => n.id));
      const next = [...list, ...r.items.filter((n) => !seen.has(n.id))];
      loaded.current = next.length;
      setList(next);
      setListTotal(r.total);
    } catch {
      /* the button stays, so it can be tried again */
    } finally {
      setMore(false);
    }
  };

  const total = feed?.total ?? 0;
  const counts = useMemo(
    () => Object.fromEntries(FILTERS.map((f) => [f.id, f.kinds.length ? f.kinds.reduce((t, k) => t + (feed?.counts[k] ?? 0), 0) : total])) as Record<Filter, number>,
    [feed, total],
  );
  const groups = useMemo(() => groupByDay(list), [list]);
  const left = listTotal - list.length;
  const unread = open ? 0 : (feed?.unread ?? 0);

  const setPrefs = (p: Parameters<typeof call<'notify:setPrefs'>>[1]) => void call('notify:setPrefs', p).then(setFeed).catch(() => undefined);
  const snoozed = feed?.status === 'snoozed';

  return (
    <div className="pop-anchor nb" ref={ref}>
      <button
        className={`nb-btn ${open ? 'on' : ''} ${unread ? 'has' : ''} ${snoozed ? 'snoozed' : ''}`}
        onClick={() => (open ? close() : void openPanel())}
        aria-label={unread ? `${unread} new notifications` : 'Notifications'}
        aria-expanded={open}
        title={snoozed ? 'Notifications paused' : unread ? `${unread} new` : 'Notifications'}
      >
        <span key={ring} className={`nb-bell ${ring ? 'ring' : ''}`}>
          <BellIcon muted={snoozed} />
        </span>
        {unread > 0 && <span className="nb-count">{unread > 99 ? '99+' : unread}</span>}
      </button>

      {open && (
        <div className="ui-pop nb-pop pop-in" role="dialog" aria-label="Notifications">
          <div className="nb-head">
            <div className="grow" style={{ minWidth: 0 }}>
              <div className="nb-title">Notifications</div>
              <div className="nb-sub">
                {feed && feed.status !== 'signed-out' ? (
                  <>
                    <span className="nb-provs" aria-hidden>
                      {providers.map((p) => (
                        <ProviderMono key={p} id={p} size={13} />
                      ))}
                    </span>{' '}
                    {accountCount} account{accountCount === 1 ? '' : 's'} · {feed.watching.length} {feed.watching.length === 1 ? 'repository' : 'repositories'}
                    {feed.status === 'ok' ? feed.checkedAt && <> · checked {relTime(feed.checkedAt)}</> : <span className="nb-status"> · {feed.status === 'snoozed' ? 'paused' : (feed.message ?? feed.status)}</span>}
                  </>
                ) : (
                  'No account yet'
                )}
              </div>
            </div>
            <button
              className="nb-icon-btn"
              title="Check now"
              aria-label="Check now"
              onClick={() => {
                setRefreshing(true);
                void call('notify:refresh')
                  .then(apply)
                  .finally(() => setRefreshing(false));
              }}
            >
              {refreshing ? <BabaMini /> : <Hourglass />}
            </button>
            <button className={`nb-icon-btn ${showPrefs ? 'on' : ''}`} title="Notification settings" aria-label="Notification settings" onClick={() => setShowPrefs((v) => !v)}>
              <Icon name="settings" size={14} />
            </button>
          </div>

          {showPrefs && feed && (
            <div className="nb-prefs">
              <label className="nb-pref">
                <span className="grow">
                  <strong>Desktop notifications</strong>
                  <span className="small muted">{feed.desktopSupported ? 'A system banner when the app is in the background' : 'Not supported on this system'}</span>
                </span>
                <Switch checked={feed.prefs.desktop} disabled={!feed.desktopSupported} onChange={(e) => setPrefs({ desktop: e.target.checked })} />
              </label>
              <div className="nb-pref">
                <span className="grow">
                  <strong>Pause</strong>
                  <span className="small muted">{snoozed && feed.prefs.snoozeUntil ? `Paused until ${new Date(feed.prefs.snoozeUntil).toLocaleString()}` : 'Stop checking for a while'}</span>
                </span>
                {snoozed ? (
                  <button className="btn sm" onClick={() => setPrefs({ snoozeUntil: null })}>
                    Resume
                  </button>
                ) : (
                  <>
                    <button className="btn sm ghost" onClick={() => setPrefs({ snoozeUntil: new Date(Date.now() + 3600_000).toISOString() })}>
                      1 hour
                    </button>
                    <button className="btn sm ghost" onClick={() => setPrefs({ snoozeUntil: tomorrowMorning() })}>
                      Until tomorrow
                    </button>
                  </>
                )}
              </div>
            </div>
          )}

          {total > 0 && (
            <div className="nb-filters" role="tablist">
              {FILTERS.filter((f) => f.id === 'all' || counts[f.id] > 0).map((f) => (
                <button key={f.id} role="tab" aria-selected={filter === f.id} className={`nb-chip ${filter === f.id ? 'on' : ''}`} onClick={() => setFilter(f.id)}>
                  {f.label} <span className="nb-chip-n">{counts[f.id]}</span>
                </button>
              ))}
            </div>
          )}

          <div className="nb-list">
            {total === 0 ? (
              <NothingNew feed={feed} />
            ) : (
              groups.map(([day, list]) => (
                <section key={day} className="nb-day">
                  <div className="nb-day-title">{day}</div>
                  {list.map((n, i) => (
                    <Item key={n.id} n={n} isNew={fresh.has(n.id)} delay={i} />
                  ))}
                </section>
              ))
            )}
            {total > 0 && left > 0 && (
              <button className="nb-more" onClick={() => void loadMore()} disabled={more} aria-busy={more || undefined}>
                {more && <BabaMini />}
                {`Show ${Math.min(PAGE, left)} more`}
                <span className="nb-more-n">{left} older</span>
              </button>
            )}
          </div>

          {total > 0 && (
            <div className="nb-foot">
              <span className="small muted grow">{fresh.size ? `${fresh.size} new · marked as read` : 'All caught up'}</span>
              <button className="btn sm ghost" onClick={() => void call('notify:clear').then(setFeed)}>
                Clear all
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

function Item({ n, isNew, delay }: { n: AppNotification; isNew: boolean; delay: number }) {
  const quote = n.kind === 'comment' || n.kind === 'review';
  return (
    <article className={`nb-item tone-${n.tone} ${isNew ? 'new' : ''}`} style={{ animationDelay: `${Math.min(delay, 8) * 25}ms` }}>
      <div className="nb-ico">
        <span className="nb-kind">{KIND_ICON[n.kind]}</span>
        {n.actor && (
          <span className="nb-actor">
            <Avatar name={n.actor} />
          </span>
        )}
      </div>
      <div className="nb-body">
        <div className="nb-line">
          <strong>{n.actor ?? (n.kind === 'worktree' ? 'This computer' : 'Someone')}</strong>{' '}
          <span className="nb-action">{n.action}</span> <strong className="nb-subject">{n.subject}</strong>
          {n.number ? <span className="nb-num"> #{n.number}</span> : null}
        </div>
        {n.detail && <div className={`nb-detail ${quote ? 'quote' : ''} ${n.kind === 'push' ? 'commit' : ''}`}>{n.detail}</div>}
        <div className="nb-meta">
          <Badge className="nb-tag" title="Repository">
            {n.repo}
          </Badge>
          {n.ref && n.kind !== 'branch-create' && n.kind !== 'branch-delete' && n.kind !== 'tag' && (
            <Badge className="nb-tag" tone="info" title="Branch">
              {n.ref}
            </Badge>
          )}
          <Badge className="nb-tag" title={`${providerInfo(n.provider ?? 'github').name} · ${n.accountLogin}`}>
            <ProviderMono id={n.provider ?? 'github'} size={12} /> {n.accountLogin}
          </Badge>
          <span className="nb-time" title={new Date(n.at).toLocaleString()}>
            {relTime(n.at)}
          </span>
        </div>
      </div>
      {isNew && <span className="sr-only">new</span>}
    </article>
  );
}

function NothingNew({ feed }: { feed: NotificationFeed | null }) {
  const s = feed?.status;
  const [icon, title, text] =
    s === 'signed-out'
      ? [<Icon name="lock" />, 'Sign in to get notifications', feed?.message ?? '']
      : s === 'no-repos'
        ? [<Icon name="bell" />, 'Nothing to watch yet', feed?.message ?? '']
        : s === 'snoozed'
          ? [<Icon name="moon" />, 'Notifications are paused', 'Resume them from the settings above.']
          : s === 'error'
            ? [<Icon name="warn" />, 'Could not reach the servers', feed?.message ?? '']
            : [<Icon name="sparkle" />, 'All quiet', `Other people’s pushes, pull requests, comments, workflow runs and branch changes on ${feed?.watching.length ?? 0} ${feed?.watching.length === 1 ? 'repository' : 'repositories'} appear here.`];
  return (
    <EmptyState icon={icon}>
      <span title={text}>{s === 'error' && text ? `${title}: ${text}` : title}</span>
    </EmptyState>
  );
}

function BellIcon({ muted }: { muted?: boolean }) {
  return (
    <svg width="17" height="17" viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.8} strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <path d="M6 8a6 6 0 1 1 12 0c0 7 3 9 3 9H3s3-2 3-9" />
      <path d="M10.3 21a1.94 1.94 0 0 0 3.4 0" />
      {muted && <path d="M3 3l18 18" />}
    </svg>
  );
}

function groupByDay(list: AppNotification[]): [string, AppNotification[]][] {
  const today = new Date();
  const key = (d: Date) => d.toDateString();
  const yest = new Date(today);
  yest.setDate(today.getDate() - 1);
  const m = new Map<string, AppNotification[]>();
  for (const n of list) {
    const d = new Date(n.at);
    const label = key(d) === key(today) ? 'Today' : key(d) === key(yest) ? 'Yesterday' : d.toLocaleDateString(undefined, { weekday: 'short', month: 'short', day: 'numeric' });
    m.set(label, [...(m.get(label) ?? []), n]);
  }
  return [...m.entries()];
}

function tomorrowMorning(): string {
  const d = new Date();
  d.setDate(d.getDate() + 1);
  d.setHours(9, 0, 0, 0);
  return d.toISOString();
}
