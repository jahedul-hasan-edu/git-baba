import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import type { CheckState, GhLabel, GhRepoContext } from '../../../shared/github';
import type { AccountCredentialInput, FriendlyError } from '../../../shared/types';
import { call, toFriendly } from '../../services/api';
import { useApp } from '../../state/AppState';
import { AccountCredentialFields } from '../AccountCredentialFields';
import { ErrorPanel } from '../ErrorPanel';
import { Notice } from '../ui/Notice';
import { useTopLayer } from '../ui/useTopLayer';
import { Button } from '../ui/Button';
import { EmptyState } from '../ui/EmptyState';
import { OptionRow } from '../ui/Menu';
import { SearchField } from '../ui/SearchField';
import { rove } from '../ui/rove';
import { Badge } from '../ui/Badge';
import { ProviderMono } from '../ProviderMono';
import { Icon } from '../ui/Icon';

// ---------------------------------------------------------------------------
// Data loading
// ---------------------------------------------------------------------------

/** Loads GitHub data; reloads when deps change or the active account/session changes. */
export function useGh<T>(fn: () => Promise<T>, deps: unknown[]) {
  const { ghKey } = useApp();
  const [data, setData] = useState<T | null>(null);
  const [error, setError] = useState<FriendlyError | null>(null);
  const [loading, setLoading] = useState(true);
  const seq = useRef(0);
  const reload = useCallback(async () => {
    const my = ++seq.current;
    setLoading(true);
    setError(null);
    try {
      const d = await fn();
      if (my === seq.current) setData(d);
    } catch (err) {
      if (my === seq.current) {
        setError(toFriendly(err));
        setData(null);
      }
    } finally {
      if (my === seq.current) setLoading(false);
    }
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [...deps, ghKey]);
  useEffect(() => {
    void reload();
  }, [reload]);
  return { data, error, loading, reload, setData };
}

/** Runs a mutation with busy state, toast on success and error dialog on failure. */
export function useMutation() {
  const { toast, showError, refreshSession } = useApp();
  const [busy, setBusy] = useState(false);
  const run = useCallback(
    async <T,>(fn: () => Promise<T>, success?: string): Promise<T | undefined> => {
      setBusy(true);
      try {
        const r = await fn();
        if (success) toast(success);
        return r;
      } catch (err) {
        const f = toFriendly(err);
        showError(err, f.code === 'session-required' || f.code === 'session-expired' ? () => void refreshSession() : undefined);
        if (f.code === 'session-expired') void refreshSession();
        return undefined;
      } finally {
        setBusy(false);
      }
    },
    [toast, showError, refreshSession],
  );
  return { busy, run };
}

// ---------------------------------------------------------------------------
// Session gate
// ---------------------------------------------------------------------------

/**
 * GitHub features need the active account to be signed in. The token stays in main-process
 * memory only (until sign-out, app exit or 12 hours) — never written to disk.
 */
export function SessionGate({ children, what }: { children: ReactNode; what: string }) {
  const { activeAccount, accounts, session, refreshSession, setView, toast } = useApp();
  const [credential, setCredential] = useState<AccountCredentialInput | null>(null);
  const onCred = useCallback((c: AccountCredentialInput | null) => setCredential(c), []);
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<FriendlyError | null>(null);
  const [key, setKey] = useState(0);

  if (!activeAccount) {
    return (
      <div className="content">
        <EmptyState
          action={
            <Button variant="main" onClick={() => setView('accounts')}>
              Manage accounts
            </Button>
          }
        >
          Add a GitHub account to use {what}.
        </EmptyState>
      </div>
    );
  }
  if (session?.active) return <>{children}</>;

  const signIn = async () => {
    if (!credential) return;
    setBusy(true);
    setError(null);
    try {
      await call('session:signIn', { credential });
      await refreshSession();
      toast(`Signed in as ${activeAccount.login} (session kept in memory only)`);
    } catch (err) {
      setError(toFriendly(err));
      setKey((k) => k + 1);
    } finally {
      setBusy(false);
    }
  };

  return (
    <div className="content">
      <div className="page" style={{ maxWidth: 620 }}>
        <div className="card">
          <h3><Icon name="lock" size={14} /> Sign in to {activeAccount.login}</h3>
          <p className="small">
            {what} load data from GitHub as the account selected in the header. You sign in once: the token is checked with GitHub and kept encrypted in the OS keychain, so you
            stay signed in until you sign out. If you change your GitHub password or the token is revoked, Git Baba asks you to sign in again.
          </p>
          {error && <ErrorPanel error={error} />}
          <AccountCredentialFields key={key} account={activeAccount} encryptionAvailable={!!accounts?.encryptionAvailable} purpose={`sign in and use ${what}`}
            retention="then kept in the OS keychain until you sign out"
            onChange={onCred}
          />
          <div className="row mt">
            <span className="small muted grow">Open a repository of the other account and the app moves to it.</span>
            <Button variant="main" busy={busy} disabled={!credential} onClick={signIn}>
              Sign in
            </Button>
          </div>
        </div>
      </div>
    </div>
  );
}

// ---------------------------------------------------------------------------
// Repository context bar
// ---------------------------------------------------------------------------

export function GhContextBar({ ctx, extra }: { ctx: GhRepoContext; extra?: ReactNode }) {
  return (
    <div className="gh-context">
      <span>
        <strong>
          {ctx.owner}/{ctx.name}
        </strong>{' '}
        <span className="muted small">{ctx.isPrivate ? 'private' : 'public'}</span>
      </span>
      <span className="muted small">
        {ctx.via === 'gh' ? (
          <span title="Connected with your GitHub sign-in (GitHub CLI) because the account token cannot read this repository">
            <ProviderMono id="github" size={16} /> connected as <strong>{ctx.account}</strong>
          </span>
        ) : (
          <>
            signed in as <strong>{ctx.account}</strong>
          </>
        )}{' '}
        · role {ctx.permissions.level.toLowerCase()}
      </span>
      {ctx.accountMismatch && (
        <span className="badge warn" title="This repository is associated with another account. Actions use the account selected in the header.">
          repo account: {ctx.accountMismatch}
        </span>
      )}
      <span className="spacer" />
      {extra}
    </div>
  );
}

// ---------------------------------------------------------------------------
// Small display components
// ---------------------------------------------------------------------------

export function relTime(iso: string | null | undefined): string {
  if (!iso) return '—';
  const s = (Date.now() - new Date(iso).getTime()) / 1000;
  if (s < 60) return 'just now';
  if (s < 3600) return `${Math.floor(s / 60)} minutes ago`;
  if (s < 86400) return `${Math.floor(s / 3600)} hours ago`;
  if (s < 172800) return 'yesterday';
  if (s < 30 * 86400) return `${Math.floor(s / 86400)} days ago`;
  return new Date(iso).toLocaleDateString();
}

export function duration(ms: number | null | undefined): string {
  if (ms === null || ms === undefined || ms < 0) return '—';
  const s = Math.round(ms / 1000);
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m ${s % 60}s`;
  return `${Math.floor(m / 60)}h ${m % 60}m`;
}

/** Avatar from initials (remote images are blocked by the content security policy on purpose). */
export function LabelChip({ label, onRemove }: { label: Pick<GhLabel, 'name' | 'color'>; onRemove?: () => void }) {
  const c = `#${label.color || '888888'}`;
  return (
    <span className="label-chip" style={{ borderColor: c, color: c, background: `${c}22` }}>
      {label.name}
      {onRemove && (
        <button className="chip-x" onClick={onRemove} title="Remove">
          ×
        </button>
      )}
    </span>
  );
}

/** Merged keeps its own colour: it is neither good nor bad news. */
export function PrStateBadge({ state, isDraft }: { state: string; isDraft?: boolean }) {
  if (state === 'MERGED') return <Badge className="pr-merged">Merged</Badge>;
  if (state === 'CLOSED') return <Badge tone="danger">Closed</Badge>;
  if (isDraft) return <Badge>Draft</Badge>;
  return <Badge tone="ok">Open</Badge>;
}

export function ChecksIcon({ state }: { state: CheckState }) {
  if (!state) return null;
  const map: Record<string, [ReactNode, string, string]> = {
    SUCCESS: [<Icon name="ok" />, 'ok', 'All checks passed'],
    FAILURE: [<Icon name="close" />, 'danger', 'Some checks failed'],
    ERROR: [<Icon name="close" />, 'danger', 'Some checks errored'],
    PENDING: [<Icon name="dot" filled />, 'warn', 'Checks in progress'],
    EXPECTED: [<Icon name="dot" filled />, 'warn', 'Waiting for checks'],
  };
  const [icon, cls, title] = map[state] ?? ['?', '', state];
  return (
    <span className={`text-${cls === 'ok' ? 'ok' : cls === 'danger' ? 'danger' : 'warn'}`} title={title}>
      {icon}
    </span>
  );
}

export function ReviewBadge({ decision }: { decision: string | null }) {
  if (!decision) return null;
  const map: Record<string, [string, string]> = {
    APPROVED: ['Approved', 'ok'],
    CHANGES_REQUESTED: ['Changes requested', 'danger'],
    REVIEW_REQUIRED: ['Review required', 'warn'],
  };
  const [label, cls] = map[decision] ?? [decision.toLowerCase(), ''];
  return <span className={`badge ${cls}`}>{label}</span>;
}

/** Plain-text rendering of GitHub markdown (no HTML is ever injected). */
export function BodyText({ text, empty = 'No description provided.' }: { text: string; empty?: string }) {
  if (!text.trim()) return <div className="muted small" style={{ fontStyle: 'italic' }}>{empty}</div>;
  return <div className="md-text">{text}</div>;
}

export { Skeleton } from '../Skeleton';

export function Unavailable({ text }: { text: string }) {
  return (
    <Notice tone="info">
      {text}
    </Notice>
  );
}

export function SeverityBadge({ severity }: { severity: string }) {
  const s = severity.toLowerCase();
  const cls = s === 'critical' || s === 'high' || s === 'error' ? 'danger' : s === 'medium' || s === 'moderate' || s === 'warning' ? 'warn' : 'info';
  return <span className={`badge ${cls}`}>{s}</span>;
}

// ---------------------------------------------------------------------------
// Picker: searchable single/multi select dropdown (GitHub-style sidebar menus)
// ---------------------------------------------------------------------------

export interface PickerOption {
  value: string;
  label: string;
  hint?: string;
  color?: string;
}

interface PickerProps {
  title: string;
  options: PickerOption[];
  selected: string[];
  multi?: boolean;
  disabled?: boolean;
  disabledReason?: string;
  onChange: (values: string[]) => void;
  /** Optional "create" entry when the search matches nothing. */
  onCreate?: (query: string) => void;
  createLabel?: string;
  trigger?: ReactNode;
  allowClear?: boolean;
}

export function Picker({ title, options, selected, multi, disabled, disabledReason, onChange, onCreate, createLabel, trigger, allowClear }: PickerProps) {
  const [open, setOpen] = useState(false);
  const [q, setQ] = useState('');
  const [draft, setDraft] = useState<string[]>(selected);
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (open) setDraft(selected);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [open]);

  const commit = useCallback(() => {
    setOpen(false);
    const a = [...draft].sort().join('\n');
    const b = [...selected].sort().join('\n');
    if (multi && a !== b) onChange(draft);
  }, [draft, selected, multi, onChange]);

  useTopLayer(open, commit, ref);

  const filtered = useMemo(() => {
    const t = q.trim().toLowerCase();
    return t ? options.filter((o) => `${o.label} ${o.hint ?? ''}`.toLowerCase().includes(t)) : options;
  }, [options, q]);

  const toggle = (v: string) => {
    if (!multi) {
      setOpen(false);
      onChange(selected[0] === v ? [] : [v]);
      return;
    }
    setDraft((d) => (d.includes(v) ? d.filter((x) => x !== v) : [...d, v]));
  };

  return (
    <div className="picker" ref={ref}>
      <button className="picker-trigger" disabled={disabled} title={disabled ? disabledReason : undefined} onClick={() => (open ? commit() : setOpen(true))}>
        {trigger ?? (
          <>
            <span>{title}</span> <span className="muted"><Icon name="settings" size={14} /></span>
          </>
        )}
      </button>
      {open && (
        <div className="ui-menu ui-pick ui-menu-left picker-menu" onKeyDown={(e) => rove(e, 'option', 'y')}>
          <SearchField autoFocus value={q} onChange={setQ} label={title} placeholder={`${title}…`} />
          <div className="ui-pick-list" role="listbox" aria-label={title} aria-multiselectable={multi || undefined}>
            {allowClear && !multi && selected.length > 0 && (
              <OptionRow selected={false} onClick={() => (setOpen(false), onChange([]))}>
                Clear selection
              </OptionRow>
            )}
            {filtered.map((o) => (
              <OptionRow key={o.value} selected={(multi ? draft : selected).includes(o.value)} icon={o.color && <span className="dot" style={{ background: `#${o.color}` }} />} note={o.hint} onClick={() => toggle(o.value)}>
                {o.label}
              </OptionRow>
            ))}
            {onCreate && q.trim() && !options.some((o) => o.label.toLowerCase() === q.trim().toLowerCase()) && (
              <OptionRow
                selected={false}
                onClick={() => {
                  onCreate(q.trim());
                  setQ('');
                }}
              >
                + {createLabel ?? 'Create'} “{q.trim()}”
              </OptionRow>
            )}
          </div>
          {filtered.length === 0 && !onCreate && <EmptyState small>No matches</EmptyState>}
          {multi && (
            <div className="row" style={{ padding: 6 }}>
              <span className="spacer" />
              <button className="btn sm primary" onClick={commit}>
                Apply
              </button>
            </div>
          )}
        </div>
      )}
    </div>
  );
}

/** A labelled filter dropdown for list toolbars. */
export function FilterMenu({ label, value, options, onChange }: { label: string; value: string; options: PickerOption[]; onChange: (v: string) => void }) {
  const current = options.find((o) => o.value === value);
  return (
    <Picker
      title={`Filter by ${label.toLowerCase()}`}
      options={options}
      selected={value ? [value] : []}
      allowClear
      onChange={(v) => onChange(v[0] ?? '')}
      trigger={
        <span className={`filter-trigger ${value ? 'on' : ''}`}>
          {label}
          {current ? `: ${current.label}` : ''} ▾
        </span>
      }
    />
  );
}
