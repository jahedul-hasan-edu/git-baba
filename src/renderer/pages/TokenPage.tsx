import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import type { TokenPermissionPreset } from '../../shared/api';
import type { RegisteredApp } from '../../shared/github';
import type { DetectedApp, FriendlyError, GeneratedTokenInfo, InstallationTokenRecord, KeyHandleInfo } from '../../shared/types';
import { ConfirmDialog } from '../components/ui/ConfirmDialog';
import { Modal } from '../components/ui/Modal';
import { call, toFriendly } from '../services/api';
import { useApp } from '../state/AppState';
import { AppKeyFiles } from '../components/AppKeyFiles';
import { Notice } from '../components/ui/Notice';
import { LoadError } from '../components/ui/LoadError';
import { Button } from '../components/ui/Button';
import { Icon } from '../components/ui/Icon';

/** Raised when the saved App keys change, so the "Sign in as" dropdown can reload them. */
export const APP_KEYS_CHANGED = 'gb:app-keys-changed';
const keysChanged = () => window.dispatchEvent(new Event(APP_KEYS_CHANGED));

type Scope = 'read' | 'push' | 'pr';
const SCOPES: { id: Scope; title: string; sub: string; ico: ReactNode }[] = [
  { id: 'read', title: 'Read code', sub: 'Clone, fetch, pull', ico: <Svg d="M2 12s3.5-7 10-7 10 7 10 7-3.5 7-10 7S2 12 2 12Z M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6Z" /> },
  { id: 'push', title: 'Push code', sub: 'Write to branches', ico: <Svg d="M12 19V5M5 12l7-7 7 7" /> },
  { id: 'pr', title: 'Pull requests', sub: 'Open, comment, merge', ico: <Svg d="M6 3a2 2 0 1 0 0 4 2 2 0 0 0 0-4ZM6 7v10M6 17a2 2 0 1 0 0 4 2 2 0 0 0 0-4ZM18 17a2 2 0 1 0 0 4 2 2 0 0 0 0-4ZM18 17V9a3 3 0 0 0-3-3h-4M13 4l-2 2 2 2" /> },
];

function Svg({ d, size = 15 }: { d: string; size?: number }) {
  return (
    <svg viewBox="0 0 24 24" width={size} height={size} fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <path d={d} />
    </svg>
  );
}
const BOT = 'M5 8h14a2 2 0 0 1 2 2v8a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-8a2 2 0 0 1 2-2ZM12 4v4M9 13h.01M15 13h.01M9.5 16.5h5';

function presetFor(s: Set<Scope>): TokenPermissionPreset | null {
  if (s.has('pr') && s.has('push')) return 'push-and-pull-requests';
  if (s.has('pr')) return 'pull-requests-write';
  if (s.has('push')) return 'contents-write';
  if (s.has('read')) return 'contents-read';
  return null;
}

/** App ID per key fingerprint (public, not secret): a renamed key is asked for its App ID once, then never. */
const IDS = 'gb.appIdByKey';
const idMap = (): Record<string, string> => {
  try {
    return JSON.parse(localStorage.getItem(IDS) ?? '{}') as Record<string, string>;
  } catch {
    return {};
  }
};
const knownAppId = (fp: string) => idMap()[fp];
const rememberAppId = (fp: string, id: string) => {
  try {
    localStorage.setItem(IDS, JSON.stringify({ ...idMap(), [fp]: id }));
  } catch {
    /* not remembered */
  }
};

const mmss = (sec: number) => `${Math.floor(sec / 60)}:${String(sec % 60).padStart(2, '0')}`;

/** Create GitHub App token: drop the App's private key, the rest is detected; saved keys and tokens can be removed / revoked here. */
export function TokenPage({ onClose }: { onClose?: () => void }) {
  const { toast, activeRepo } = useApp();
  const target = activeRepo?.github ?? (activeRepo?.settings.githubApp ? { owner: activeRepo.settings.githubApp.owner, repo: activeRepo.settings.githubApp.repo } : null);
  const apiBaseUrl = activeRepo?.settings.apiBaseUrl || undefined;

  const [key, setKey] = useState<KeyHandleInfo | null>(null);
  const keyRef = useRef<string | null>(null);
  const [detecting, setDetecting] = useState(false);
  const [app, setApp] = useState<DetectedApp | null>(null);
  const [needsId, setNeedsId] = useState(false);
  const [typedId, setTypedId] = useState('');
  const [scopes, setScopes] = useState<Set<Scope>>(new Set(['read', 'push']));
  const [error, setError] = useState<FriendlyError | null>(null);
  const [busy, setBusy] = useState(false);
  const [token, setToken] = useState<GeneratedTokenInfo | null>(null);
  const tokenRef = useRef<string | null>(null);
  const [revealed, setRevealed] = useState<string | null>(null);
  const [now, setNow] = useState(Date.now());

  const [apps, setApps] = useState<RegisteredApp[]>([]);
  const [tokens, setTokens] = useState<InstallationTokenRecord[]>([]);
  const [pickApps, setPickApps] = useState<Set<string>>(new Set());
  const [pickTokens, setPickTokens] = useState<Set<string>>(new Set());
  const [confirm, setConfirm] = useState<null | { kind: 'keys'; ids: string[] } | { kind: 'tokens'; ids: string[] }>(null);

  const [appsError, setAppsError] = useState<unknown>(null);
  const loadApps = useCallback(() => {
    setAppsError(null);
    return call('gh:appsList').then(setApps).catch(setAppsError);
  }, []);
  const loadTokens = useCallback(() => call('github:tokenList').then(setTokens).catch(() => undefined), []);
  useEffect(() => {
    void loadApps();
    void loadTokens();
    const t = setInterval(() => {
      setNow(Date.now());
    }, 1000);
    const p = setInterval(() => void loadTokens(), 5000);
    return () => {
      clearInterval(t);
      clearInterval(p);
    };
  }, [loadApps, loadTokens]);

  // Closing drops the loaded key and the shown token from memory.
  useEffect(
    () => () => {
      if (keyRef.current) void call('github:discardKey', { handle: keyRef.current }).catch(() => undefined);
      if (tokenRef.current) void call('github:discardToken', { handle: tokenRef.current }).catch(() => undefined);
    },
    [],
  );

  useEffect(() => {
    if (token && now >= new Date(token.clearsAt).getTime()) {
      setToken(null);
      setRevealed(null);
      tokenRef.current = null;
    }
  }, [now, token]);

  const holdKey = (k: KeyHandleInfo) => {
    if (keyRef.current && keyRef.current !== k.handle) void call('github:discardKey', { handle: keyRef.current }).catch(() => undefined);
    keyRef.current = k.handle;
    setKey(k);
  };

  /** Detect the App (and its installation on this repository). The key stays in memory only: it is never saved. */
  const detect = async (k: KeyHandleInfo, appId?: string) => {
    setDetecting(true);
    setError(null);
    setApp(null);
    try {
      // The App ID comes from GitHub's key file name; a renamed key falls back to the ID remembered for its fingerprint.
      const d = await call('github:detectApp', { keyHandle: k.handle, fileName: k.fileName, appId: appId ?? knownAppId(k.fingerprint), owner: target?.owner, repo: target?.repo, apiBaseUrl });
      rememberAppId(k.fingerprint, d.appId);
      setApp(d);
      setNeedsId(false);
    } catch (err) {
      const f = toFriendly(err);
      if (f.code === 'app-id-needed') setNeedsId(true);
      else setError(f);
    } finally {
      setDetecting(false);
    }
  };

  const takeKey = async (get: () => Promise<KeyHandleInfo | null>) => {
    setError(null);
    try {
      const k = await get();
      if (!k) return;
      holdKey(k);
      setTypedId('');
      await detect(k);
    } catch (err) {
      setError(toFriendly(err));
    }
  };
  const [keyPath, setKeyPath] = useState<string | null>(null);
  const fromFolder = (p: string) => {
    setKeyPath(p);
    void takeKey(() => call('github:loadKeyPath', { path: p }));
  };



  /** Use a saved key: load it from secure storage and detect again. */
  const useSaved = async (a: RegisteredApp) => {
    try {
      const k = await call('accounts:appKeyHandle', { id: a.id });
      holdKey({ ...k, fileName: a.name || a.slug });
      await detect({ ...k, fileName: a.name || a.slug }, a.appId);
    } catch (err) {
      setError(toFriendly(err));
    }
  };

  const preset = presetFor(scopes);
  const installed = !!app?.installationId;
  const canGenerate = !!key && !!app && installed && !!target && !!preset && !busy;

  const generate = async () => {
    if (!canGenerate || !key || !app || !target || !preset) return;
    setBusy(true);
    setError(null);
    try {
      if (tokenRef.current) await call('github:discardToken', { handle: tokenRef.current });
      const t = await call('github:generateToken', { appId: app.appId, owner: target.owner, repo: target.repo, installationId: app.installationId, apiBaseUrl, preset, clearAfterSeconds: 3600, keyHandle: key.handle });
      tokenRef.current = t.handle;
      setToken(t);
      setRevealed(null);
      void loadTokens();
    } catch (err) {
      setError(toFriendly(err));
    } finally {
      setBusy(false);
    }
  };

  const copy = async () => {
    if (!token) return;
    try {
      await call('github:copyToken', { handle: token.handle, clearClipboardAfterSeconds: 30 });
      toast('Token copied. The clipboard is cleared in 30 seconds.');
    } catch (err) {
      setError(toFriendly(err));
    }
  };
  const reveal = async () => {
    if (!token) return;
    try {
      setRevealed((await call('github:revealToken', { handle: token.handle })).token);
      setTimeout(() => setRevealed(null), 15_000);
    } catch (err) {
      setError(toFriendly(err));
    }
  };

  const removeKeys = async (ids: string[]) => {
    let n = 0;
    for (const id of ids) {
      try {
        await call('gh:appsRemove', { id, confirmed: true });
        n++;
      } catch (err) {
        setError(toFriendly(err));
      }
    }
    setPickApps(new Set());
    void loadApps();
    keysChanged();
    if (n) toast(`${n} saved key${n > 1 ? 's' : ''} removed`);
  };

  const revokeTokens = async (ids: string[]) => {
    let ok = 0;
    let failed = 0;
    for (const id of ids) {
      try {
        const r = await call('github:tokenRevoke', { id, confirmed: true });
        if (r.status === 'revoked') ok++;
        else failed++;
      } catch {
        failed++;
      }
    }
    if (token && ids.length) {
      // The token shown above may be one of them.
      const shown = tokens.find((t) => ids.includes(t.id) && t.masked === token.maskedToken);
      if (shown) {
        tokenRef.current = null;
        setToken(null);
      }
    }
    setPickTokens(new Set());
    void loadTokens();
    toast(failed ? `${ok} revoked, ${failed} could not be revoked (they expire within the hour)` : `${ok} token${ok > 1 ? 's' : ''} revoked`, failed ? 'warning' : 'success');
  };

  const activeTokens = tokens.filter((t) => (t.status === 'active' || t.status === 'revoke-failed') && new Date(t.expiresAt).getTime() > now);
  const toggle = <T,>(set: Set<T>, v: T) => {
    const n = new Set(set);
    if (n.has(v)) n.delete(v);
    else n.add(v);
    return n;
  };
  const secondsLeft = token ? Math.max(0, Math.round((new Date(token.clearsAt).getTime() - now) / 1000)) : 0;

  const footer = (
    <>
      <button className="btn" onClick={onClose}>
        Cancel
      </button>
      <Button variant="main" busy={busy} onClick={() => void generate()} disabled={!canGenerate} title={!key ? 'Add the private key first' : !installed ? 'The App is not installed on this repository' : !preset ? 'Choose what the token should do' : ''}>
        Generate · 1 hour
      </Button>
    </>
  );

  const body = (
    <div className="tk">
      {error && <Notice tone="danger">{error.message}</Notice>}

      {token ? (
        <div className="tk-result">
          <div className="tk-result-top">
            <span className="tk-ok"><Icon name="ok" size={14} /> Token ready</span>
            <span className="grow" />
            <span className="small muted">clears in {mmss(secondsLeft)}</span>
          </div>
          <div className="token-box">{revealed ?? token.maskedToken}</div>
          <div className="tk-result-acts">
            <button className="btn sm primary" onClick={() => void copy()}>
              Copy
            </button>
            <button className="btn sm" onClick={() => void reveal()} disabled={!!revealed}>
              {revealed ? 'Visible 15s' : 'Reveal'}
            </button>
            <span className="grow" />
            <button className="btn sm ghost" onClick={() => setToken(null)}>
              New token
            </button>
          </div>
        </div>
      ) : (
        <AppKeyFiles value={keyPath} onPick={(f) => fromFolder(f.path)} />
      )}


      {/* One line: App · repository · status. */}
      {key && (
        <div className="tk-line">
          <Svg d={BOT} size={14} />
          <span className="mono ellipsis">{app ? app.appName : detecting ? 'Checking…' : needsId ? 'App not recognised' : '—'}</span>
          <span className="muted">→</span>
          <span className="mono ellipsis grow">{target ? `${target.owner}/${target.repo}` : 'No GitHub repository'}</span>
          {needsId && !app ? (
            <span className="tk-appid">
              <input value={typedId} onChange={(e) => setTypedId(e.target.value.replace(/\D/g, ''))} placeholder="App ID" inputMode="numeric" aria-label="App ID" autoFocus />
              <button className="btn sm" disabled={!typedId || detecting} onClick={() => void detect(key, typedId)}>
                Check
              </button>
            </span>
          ) : app ? (
            installed ? <span className="tk-st ok"><Icon name="ok" size={14} /> Installed</span> : <span className="tk-st warn">Not installed</span>
          ) : null}
        </div>
      )}

      <div className="tk-chips" role="group" aria-label="Token can">
        {SCOPES.map((s) => {
          const on = scopes.has(s.id);
          return (
            <button key={s.id} type="button" role="checkbox" aria-checked={on} className={`tk-chip ${on ? 'on' : ''}`} onClick={() => setScopes((cur) => toggle(cur, s.id))} title={s.sub}>
              {s.ico} {s.title}
            </button>
          );
        })}
      </div>

      {!!appsError && <LoadError what="your saved apps" error={appsError} onRetry={() => void loadApps()} />}
      {apps.some((a) => a.hasKey) && (
        <div className="tk-list">
          <div className="tk-list-h">
            <span title="Saved by an older version · remove them; keys are read from your folder now">Saved keys</span>
            <span className="tk-n">{apps.length}</span>
            <span className="grow" />
            {pickApps.size > 0 && (
              <button className="tk-link danger" onClick={() => setConfirm({ kind: 'keys', ids: [...pickApps] })}>
                Remove {pickApps.size}
              </button>
            )}
          </div>
          {apps.map((a) => (
            <div key={a.id} className={`tk-li ${pickApps.has(a.id) ? 'on' : ''}`}>
              <button className={`tk-cb ${pickApps.has(a.id) ? 'on' : ''}`} onClick={() => setPickApps((s) => toggle(s, a.id))} aria-label={`Select ${a.name}`}>
                {pickApps.has(a.id) && <Icon name="ok" size={14} />}
              </button>
              <button className="tk-li-main" onClick={() => void useSaved(a)} title="Use this key once" disabled={!a.hasKey}>
                <strong className="mono ellipsis">{a.name || a.slug}</strong>
                <span className="small muted">
                  App {a.appId}
                  {a.hasKey ? '' : ' · key unreadable'}
                </span>
              </button>
              <button className="tk-x" onClick={() => setConfirm({ kind: 'keys', ids: [a.id] })} title="Remove this saved key" aria-label="Remove saved key">
                ×
              </button>
            </div>
          ))}
        </div>
      )}

      {activeTokens.length > 0 && (
        <div className="tk-list">
          <div className="tk-list-h">
            <span>Active tokens</span>
            <span className="tk-n">{activeTokens.length}</span>
            <span className="grow" />
            <button className="tk-link danger" onClick={() => setConfirm({ kind: 'tokens', ids: pickTokens.size ? [...pickTokens] : activeTokens.map((t) => t.id) })}>
              {pickTokens.size ? `Revoke ${pickTokens.size}` : 'Revoke all'}
            </button>
          </div>
          {activeTokens.map((t) => (
            <div key={t.id} className={`tk-li ${pickTokens.has(t.id) ? 'on' : ''}`}>
              <button className={`tk-cb ${pickTokens.has(t.id) ? 'on' : ''}`} onClick={() => setPickTokens((s) => toggle(s, t.id))} aria-label={`Select ${t.masked}`}>
                {pickTokens.has(t.id) && <Icon name="ok" size={14} />}
              </button>
              <span className="tk-li-main static">
                <strong className="mono ellipsis">{t.masked}</strong>
                <span className="small muted ellipsis">
                  {t.repositories.join(', ') || '—'} · {Object.keys(t.permissions).filter((k) => k !== 'metadata').join(', ')} · {mmss(Math.max(0, Math.round((new Date(t.expiresAt).getTime() - now) / 1000)))} left
                </span>
              </span>
              <button className="tk-link danger" onClick={() => setConfirm({ kind: 'tokens', ids: [t.id] })}>
                Revoke
              </button>
            </div>
          ))}
        </div>
      )}


      {confirm && (
        <ConfirmDialog
          title={confirm.kind === 'keys' ? `Remove ${confirm.ids.length} saved key${confirm.ids.length > 1 ? 's' : ''}` : `Revoke ${confirm.ids.length} token${confirm.ids.length > 1 ? 's' : ''}`}
          explanation={
            confirm.kind === 'keys' ? (
              <>Deletes the saved private key from this computer and unlinks it from repositories that use it.</>
            ) : (
              <>Revokes the token on GitHub.</>
            )
          }
          impact={confirm.kind === 'keys' ? 'You need the .pem file again to use this App here.' : 'Anything still using the token stops working immediately. This cannot be undone.'}
          affected={confirm.kind === 'keys' ? confirm.ids.map((id) => apps.find((a) => a.id === id)?.name ?? id) : confirm.ids.map((id) => tokens.find((t) => t.id === id)?.masked ?? id)}
          confirmLabel={confirm.kind === 'keys' ? 'Remove' : 'Revoke'}
          danger
          onCancel={() => setConfirm(null)}
          onConfirm={async () => {
            const c = confirm;
            setConfirm(null);
            if (c.kind === 'keys') await removeKeys(c.ids);
            else await revokeTokens(c.ids);
          }}
        />
      )}
    </div>
  );

  if (!onClose) return body;
  return (
    <Modal title="Create GitHub App token" icon={<span className="tk-head-ico"><Svg d={BOT} size={16} /></span>} onClose={onClose} busy={busy} working="Creating the token" footer={footer}>
      {body}
    </Modal>
  );
}
