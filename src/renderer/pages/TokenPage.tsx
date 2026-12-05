import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import type { TokenPermissionPreset } from '../../shared/api';
import type { RegisteredApp } from '../../shared/github';
import type { DetectedApp, FriendlyError, GeneratedTokenInfo, InstallationTokenRecord, KeyHandleInfo } from '../../shared/types';
import { ConfirmDialog } from '../dialogs/ConfirmDialog';
import { Modal } from '../components/Modal';
import { call, pathForFile, toFriendly } from '../services/api';
import { useApp } from '../state/AppState';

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
const BOOK = 'M5 4h11a3 3 0 0 1 3 3v13H8a3 3 0 0 1-3-3ZM5 17a3 3 0 0 1 3-3h11';
const SHIELD = 'M12 3 5 6v5c0 4.5 3 8.3 7 10 4-1.7 7-5.5 7-10V6l-7-3Z';

function presetFor(s: Set<Scope>): TokenPermissionPreset | null {
  if (s.has('pr') && s.has('push')) return 'push-and-pull-requests';
  if (s.has('pr')) return 'pull-requests-write';
  if (s.has('push')) return 'contents-write';
  if (s.has('read')) return 'contents-read';
  return null;
}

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
  const [dropping, setDropping] = useState(false);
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

  const loadApps = useCallback(() => call('gh:appsList').then(setApps).catch(() => setApps([])), []);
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

  /** Detect the App (and its installation on this repository), then save the key so it shows in "Sign in as". */
  const detect = async (k: KeyHandleInfo, appId?: string) => {
    setDetecting(true);
    setError(null);
    setApp(null);
    try {
      const d = await call('github:detectApp', { keyHandle: k.handle, fileName: k.fileName, appId, owner: target?.owner, repo: target?.repo, apiBaseUrl });
      setApp(d);
      setNeedsId(false);
      if (!apps.some((a) => a.appId === d.appId && a.hasKey)) {
        try {
          const rec = await call('gh:appsAdd', { appId: d.appId, keyHandle: k.handle, apiBaseUrl });
          // Saving took the key out of memory: hold the saved copy for generating.
          holdKey({ ...(await call('accounts:appKeyHandle', { id: rec.id })), fileName: k.fileName, folder: k.folder });
          void loadApps();
          keysChanged();
        } catch {
          /* the key still works for this token; it just is not saved */
        }
      }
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
  const chooseFile = () => void takeKey(() => call('github:loadKeyFile'));
  const fromDrop = (f: File) => {
    const path = pathForFile(f);
    void takeKey(() => (path ? call('github:loadKeyPath', { path }) : f.text().then((privateKey) => call('github:putKey', { privateKey }))));
  };
  const fromPaste = (text: string) => {
    if (!text.includes('PRIVATE KEY')) return toast('That is not a private key (.pem).', 'warning');
    void takeKey(() => call('github:putKey', { privateKey: text.trim() }));
  };

  // Ctrl+V anywhere in the modal pastes a key.
  useEffect(() => {
    const onPaste = (e: ClipboardEvent) => {
      const t = e.target as HTMLElement | null;
      if (t && (t.tagName === 'INPUT' || t.tagName === 'TEXTAREA')) return;
      const text = e.clipboardData?.getData('text') ?? '';
      if (text) {
        e.preventDefault();
        fromPaste(text);
      }
    };
    window.addEventListener('paste', onPaste);
    return () => window.removeEventListener('paste', onPaste);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [apps, target?.owner, target?.repo]);

  const clearKey = () => {
    if (keyRef.current) void call('github:discardKey', { handle: keyRef.current }).catch(() => undefined);
    keyRef.current = null;
    setKey(null);
    setApp(null);
    setNeedsId(false);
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
      <button className="btn primary" onClick={() => void generate()} disabled={!canGenerate} title={!key ? 'Add the private key first' : !installed ? 'The App is not installed on this repository' : !preset ? 'Choose what the token should do' : ''}>
        {busy ? 'Generating…' : 'Generate · 1 hour'}
      </button>
    </>
  );

  const body = (
    <div className="tk">
      {error && <div className="banner danger small">{error.message}</div>}

      {token ? (
        <div className="tk-result">
          <div className="tk-result-top">
            <span className="tk-ok">✓ Token ready</span>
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
      ) : key ? (
        <div className="tk-drop loaded">
          <span className="tk-drop-ico">
            <Svg d="M15.5 7.5a3.5 3.5 0 1 1-4.9 3.2L4 17.3V20h2.7l.8-.8V18h1.2l.8-.8V16h1.2l1.6-1.6a3.5 3.5 0 0 1 3.2-6.9Z" size={18} />
          </span>
          <span className="tk-drop-text">
            <strong className="mono ellipsis">{key.fileName}</strong>
            <span className="small muted ellipsis" title={key.folder}>
              {key.folder ?? 'in memory'}
            </span>
          </span>
          <button className="tk-x" onClick={clearKey} title="Remove this key" aria-label="Remove key">
            ×
          </button>
        </div>
      ) : (
        <div
          className={`tk-drop ${dropping ? 'over' : ''}`}
          onDragOver={(e) => {
            e.preventDefault();
            setDropping(true);
          }}
          onDragLeave={() => setDropping(false)}
          onDrop={(e) => {
            e.preventDefault();
            setDropping(false);
            const f = e.dataTransfer.files[0];
            if (f) fromDrop(f);
          }}
        >
          <span className="tk-drop-ico big">
            <Svg d="M12 16V4M6.5 9.5 12 4l5.5 5.5M4 20h16" size={20} />
          </span>
          <strong>Drop your app’s private key (.pem)</strong>
          <span className="small muted">
            or <a onClick={chooseFile}>choose a file</a> · paste with Ctrl V
          </span>
        </div>
      )}

      <div className="tk-sep">
        <span>then we detect the rest</span>
      </div>

      <div className="tk-detect">
        <div className="tk-drow">
          <span className="tk-tile">
            <Svg d={BOT} />
          </span>
          <span className="tk-dtext">
            <strong className="mono">{app ? app.appName : 'GitHub App'}</strong>
            <span className="mono small muted">{app ? `App ID ${app.appId} · ${app.source === 'file-name' ? 'from key file' : 'entered'}` : key ? (detecting ? 'checking the key…' : needsId ? 'not found from the file name' : '—') : 'waiting for the key'}</span>
          </span>
          {needsId && key && !app ? (
            <span className="tk-appid">
              <input value={typedId} onChange={(e) => setTypedId(e.target.value.replace(/\D/g, ''))} placeholder="App ID" inputMode="numeric" aria-label="App ID" autoFocus />
              <button className="btn sm" disabled={!typedId || detecting} onClick={() => void detect(key, typedId)}>
                Check
              </button>
            </span>
          ) : app ? (
            <span className="tk-st ok">✓ Valid key</span>
          ) : detecting ? (
            <span className="tk-st">…</span>
          ) : null}
        </div>
        <div className="tk-drow">
          <span className="tk-tile">
            <Svg d={BOOK} />
          </span>
          <span className="tk-dtext">
            <strong className="mono">{target ? `${target.owner}/${target.repo}` : 'No GitHub repository open'}</strong>
            <span className="small muted">{app ? (installed ? `Installed · installation ${app.installationId}` : 'App not installed here') : '—'}</span>
          </span>
          {app && (installed ? <span className="tk-st ok">✓ Found</span> : <span className="tk-st warn">Not installed</span>)}
        </div>
      </div>

      <div className="tk-q">What should the token do?</div>
      <div className="tk-scopes">
        {SCOPES.map((s) => {
          const on = scopes.has(s.id);
          return (
            <button key={s.id} type="button" role="checkbox" aria-checked={on} className={`tk-scope ${on ? 'on' : ''}`} onClick={() => setScopes((cur) => toggle(cur, s.id))}>
              <span className="tk-scope-top">
                <span className={`tk-cb ${on ? 'on' : ''}`}>{on && '✓'}</span>
                {s.ico}
                <strong>{s.title}</strong>
              </span>
              <span className="small muted">{s.sub}</span>
            </button>
          );
        })}
      </div>

      {apps.length > 0 && (
        <div className="tk-list">
          <div className="tk-list-h">
            <span>Saved keys</span>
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
                {pickApps.has(a.id) && '✓'}
              </button>
              <button className="tk-li-main" onClick={() => void useSaved(a)} title="Use this key" disabled={!a.hasKey}>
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
                {pickTokens.has(t.id) && '✓'}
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

      <div className="tk-note">
        <Svg d={SHIELD} size={13} /> Keys are saved encrypted on this computer · tokens stay in memory only — never written to disk or logs.
      </div>

      {confirm && (
        <ConfirmDialog
          title={confirm.kind === 'keys' ? `Remove ${confirm.ids.length} Saved Key${confirm.ids.length > 1 ? 's' : ''}` : `Revoke ${confirm.ids.length} Token${confirm.ids.length > 1 ? 's' : ''}`}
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
    <Modal title="Create GitHub App token" icon={<span className="tk-head-ico"><Svg d={BOT} size={16} /></span>} size="wide" onClose={onClose} footer={footer}>
      {body}
    </Modal>
  );
}
