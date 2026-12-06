import { useEffect, useLayoutEffect, useRef, useState } from 'react';
import { AppKeyFiles } from './AppKeyFiles';
import { createPortal } from 'react-dom';
import type { AuthInput, AuthOption, GitHubAppConfig, KeyHandleInfo, ProviderConnection, SavedSshKey, SshKeyInfo, SshLocalKey } from '../../shared/types';
import { providerInfo } from '../../shared/providers';
import { call, toFriendly } from '../services/api';
import { useApp } from '../state/AppState';
import { remoteAuthDefault } from '../../shared/authDefaults';
import { Face } from './github/Face';
import type { RegisteredApp } from '../../shared/github';

/** Same event the token window raises when saved App keys change. */
const APP_KEYS_CHANGED = 'gb:app-keys-changed';

export interface AuthSelection {
  input: AuthInput | null;
  /** Human description of the credential, without the secret. */
  summary: string;
}

interface Props {
  options: AuthOption[];
  githubApp?: GitHubAppConfig;
  /** owner/repo of the remote (kept for callers; the App comes from the repository's settings). */
  remoteOwnerRepo?: { owner: string; repo: string } | null;
  canSave: boolean;
  savedSshKey?: SavedSshKey | null;
  /** Repository the operation is for. */
  repoId?: string;
  purpose: 'push' | 'fetch' | 'pr' | 'clone';
  onChange: (sel: AuthSelection) => void;
  /** Label above the picker, e.g. "Merge as". */
  asLabel?: string;
  /** GitHub login of the account row. */
  account?: string | null;
  /** Which action's default (Security & access) to preselect; by default push → push, fetch → pull. */
  action?: 'push' | 'pull' | 'merge';
}

const AS_VERB: Record<Props['purpose'], string> = { push: 'Push as', fetch: 'Sign in as', pr: 'Create as', clone: 'Clone as' };

type SshKey = Pick<SshKeyInfo, 'handle' | 'fileName' | 'encrypted' | 'fingerprint'> & { type?: string };
type Choice =
  | { kind: 'conn'; id: string }
  | { kind: 'account' }
  | { kind: 'saved-pat' }
  | { kind: 'ssh'; key: SshKey }
  | { kind: 'app' }
  | { kind: 'reg'; id: string }
  | { kind: 'none' };

const sameChoice = (a: Choice | null, b: Choice) =>
  !!a && a.kind === b.kind && (a.kind !== 'conn' || a.id === (b as { id: string }).id) && (a.kind !== 'ssh' || a.key.handle === (b as { key: SshKey }).key.handle) && (a.kind !== 'reg' || a.id === (b as { id: string }).id);

const shortFp = (fp: string | null | undefined) => (fp ? `${fp.replace(/^SHA256:/, '').slice(0, 10)}…` : '');
const keyType = (k: SshKey) => (k.type ?? '').replace(/^ssh-/, '') || 'key';

function KeyIcon() {
  return (
    <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <circle cx="7.5" cy="15.5" r="3.5" />
      <path d="m10 13 9-9M16 7l2.5 2.5M14 9l2 2" />
    </svg>
  );
}
function BotIcon() {
  return (
    <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <rect x="4" y="7" width="16" height="12" rx="3" />
      <path d="M12 3v4M9 12h.01M15 12h.01M9.5 15.5h5" />
    </svg>
  );
}
function FileIcon() {
  return (
    <svg viewBox="0 0 24 24" width="15" height="15" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
      <path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z" />
      <path d="M14 3v5h5" />
    </svg>
  );
}

/**
 * "Sign in as": one dropdown to choose the credential for ONE operation — the repository's account,
 * an SSH key on this computer, or the repository's GitHub App. Secrets (passphrase, key) live in
 * this component's state only and disappear when the dialog closes.
 */
const SIGN_IN_TEXT = { account: '👤 Account', ssh: '🔑 SSH', app: '🤖 GitHub App' } as const;

/** With "Sign in as" saved for the repository nothing is asked: the saved choice is used (resolved in main). */
export function AuthMethodPicker(props: Props) {
  const { repos } = useApp();
  const si = repos.find((r) => r.id === props.repoId)?.settings.signIn;
  // Reported once per saved choice (callers often pass a new onChange every render).
  const onChange = useRef(props.onChange);
  onChange.current = props.onChange;
  const others = si?.others;
  useEffect(() => {
    if (others) onChange.current({ input: { method: 'configured' }, summary: `Saved sign-in · ${SIGN_IN_TEXT[others].slice(3)}` });
  }, [others]);
  if (!si) return <AuthMethodChooser {...props} />;
  return (
    <div className="sia-saved" title="Saved in Security & Access">
      {props.asLabel && <span className="muted small">{props.asLabel}</span>} <span>{SIGN_IN_TEXT[si.others]}</span>
    </div>
  );
}

function AuthMethodChooser({ options, githubApp, remoteOwnerRepo, savedSshKey = null, repoId, purpose, onChange, asLabel, account: accountProp, action }: Props) {
  const { activeAccount, session, repos, requestAppSetup } = useApp();
  const repoRecord = repos.find((r) => r.id === repoId);
  const account = accountProp !== undefined ? accountProp : (repoRecord?.account?.login ?? null);
  const has = (m: AuthOption['method']) => options.some((o) => o.method === m);
  // The repository's account is the active one and signed in: git can use that sign-in directly.
  const accountReady = !!account && !!activeAccount && activeAccount.login.toLowerCase() === account.toLowerCase() && (!!session?.active || activeAccount.remembered) && has('pat');
  const patSaved = !!options.find((o) => o.method === 'pat')?.hasSaved;
  const appKeySaved = !!options.find((o) => o.method === 'github-app')?.hasSaved;
  const preset = remoteAuthDefault({
    available: options.map((o) => o.method),
    githubAppLinked: !!githubApp,
    preference: repoRecord?.settings.actionAuth?.[action ?? (purpose === 'push' ? 'push' : purpose === 'fetch' ? 'pull' : 'push')] ?? repoRecord?.settings.remoteAuth,
    sshKeyRemembered: !!savedSshKey,
    patSaved,
  });

  // Provider connections (GitLab, Bitbucket, Azure DevOps, Gitea) for this repository's own server.
  const provider = repoRecord?.provider ?? null;
  const [connections, setConnections] = useState<ProviderConnection[]>([]);
  useEffect(() => {
    if (!provider || provider.id === 'github' || purpose === 'pr') return;
    let live = true;
    void call('providers:connections')
      .then((list) => {
        if (!live) return;
        const mine = list.filter((c) => c.provider === provider.id && (provider.id === 'azure' ? (c.org ?? '').toLowerCase() === (provider.org ?? '').toLowerCase() : c.host === provider.host));
        setConnections(mine);
        if (mine.length) setChoice((cur) => cur ?? { kind: 'conn', id: mine[0].id });
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [provider?.id, provider?.host, provider?.org, purpose]);

  // SSH keys in ~/.ssh that have their private key on this computer.
  const [localKeys, setLocalKeys] = useState<SshKey[]>([]);
  const savedKey: SshKey | null = savedSshKey ? { handle: 'saved', fileName: savedSshKey.fileName, encrypted: savedSshKey.encrypted, fingerprint: savedSshKey.fingerprint } : null;
  const [pickedFile, setPickedFile] = useState<SshKey | null>(null);
  useEffect(() => {
    if (!has('ssh')) return;
    let live = true;
    void call('ssh:listKeys')
      .then((l) => {
        if (!live) return;
        const keys = l.keys
          .filter((k): k is SshLocalKey & { match: SshKeyInfo } => !!k.match)
          .map((k) => ({ handle: k.match.handle, fileName: k.match.fileName, encrypted: k.match.encrypted, fingerprint: k.fingerprint, type: k.type }));
        setLocalKeys(keys);
        setChoice((cur) => cur ?? (preset.method === 'ssh' && keys[0] ? { kind: 'ssh', key: keys[0] } : null));
      })
      .catch(() => undefined);
    return () => {
      live = false;
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  // The remembered key is listed once (not again from ~/.ssh).
  const sshKeys = [...(savedKey ? [savedKey] : []), ...(pickedFile ? [pickedFile] : []), ...localKeys.filter((k) => !savedKey || k.fingerprint !== savedKey.fingerprint)];

  const initial = (): Choice | null => {
    switch (preset.method) {
      case 'github-app':
        return githubApp ? { kind: 'app' } : null;
      case 'ssh':
        return savedKey ? { kind: 'ssh', key: savedKey } : null;
      case 'pat':
        return accountReady ? { kind: 'account' } : patSaved ? { kind: 'saved-pat' } : null;
      case 'system':
        return { kind: 'account' };
      case 'none':
        return { kind: 'none' };
      default:
        return null;
    }
  };
  const [choice, setChoice] = useState<Choice | null>(initial);
  const [open, setOpen] = useState(false);
  const [passphrase, setPassphrase] = useState('');
  const [err, setErr] = useState<string | null>(null);
  const rootRef = useRef<HTMLDivElement>(null);
  // The menu is drawn in a portal at a fixed position under (or, with no room, above) the trigger, so no dialog card
  // with overflow:hidden can clip it.
  const triggerRef = useRef<HTMLButtonElement>(null);
  const popRef = useRef<HTMLDivElement>(null);
  const [pos, setPos] = useState<{ left: number; width: number; top?: number; bottom?: number; maxHeight: number } | null>(null);

  // GitHub App private key when none is saved for the repository.
  const [appKey, setAppKey] = useState<KeyHandleInfo | null>(null);
  const [appKeyPath, setAppKeyPath] = useState<string | null>(null);
  const appKeyRef = useRef<string | null>(null);
  useEffect(
    () => () => {
      if (appKeyRef.current) void call('github:discardKey', { handle: appKeyRef.current }).catch(() => undefined);
    },
    [],
  );

  // GitHub App keys saved in this app (Create GitHub App token); a picked one is loaded from secure storage.
  const [savedApps, setSavedApps] = useState<RegisteredApp[]>([]);
  const [regKey, setRegKey] = useState<{ id: string; handle: string } | null>(null);
  const regKeyRef = useRef<string | null>(null);
  useEffect(() => {
    if (!has('github-app')) return;
    const load = () => void call('gh:appsList').then((l) => setSavedApps(l.filter((a) => a.hasKey))).catch(() => undefined);
    load();
    window.addEventListener(APP_KEYS_CHANGED, load);
    return () => {
      window.removeEventListener(APP_KEYS_CHANGED, load);
      if (regKeyRef.current) void call('github:discardKey', { handle: regKeyRef.current }).catch(() => undefined);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  useEffect(() => {
    if (choice?.kind !== 'reg' || regKey?.id === choice.id) return;
    let live = true;
    call('accounts:appKeyHandle', { id: choice.id })
      .then((k) => {
        if (!live) return void call('github:discardKey', { handle: k.handle }).catch(() => undefined);
        if (regKeyRef.current) void call('github:discardKey', { handle: regKeyRef.current }).catch(() => undefined);
        regKeyRef.current = k.handle;
        setRegKey({ id: choice.id, handle: k.handle });
      })
      .catch((e) => setErr(toFriendly(e).message));
    return () => {
      live = false;
    };
  }, [choice, regKey?.id]);

  useEffect(() => {
    if (!open) return;
    const inside = (n: Node) => !!rootRef.current?.contains(n) || !!popRef.current?.contains(n);
    const down = (e: MouseEvent) => !inside(e.target as Node) && setOpen(false);
    const key = (e: KeyboardEvent) => e.key === 'Escape' && (e.stopPropagation(), setOpen(false));
    // The menu is fixed to the window: scrolling or resizing underneath it closes it rather than leaving it adrift.
    const away = (e: Event) => !(e.target instanceof Node && popRef.current?.contains(e.target)) && setOpen(false);
    window.addEventListener('mousedown', down);
    window.addEventListener('keydown', key, true);
    window.addEventListener('scroll', away, true);
    window.addEventListener('resize', away);
    return () => {
      window.removeEventListener('mousedown', down);
      window.removeEventListener('keydown', key, true);
      window.removeEventListener('scroll', away, true);
      window.removeEventListener('resize', away);
    };
  }, [open]);

  useLayoutEffect(() => {
    if (!open || !triggerRef.current) return setPos(null);
    const r = triggerRef.current.getBoundingClientRect();
    const below = window.innerHeight - r.bottom - 14;
    const above = r.top - 14;
    const up = below < 220 && above > below;
    setPos(up ? { left: r.left, width: r.width, bottom: window.innerHeight - r.top + 6, maxHeight: Math.min(360, above) } : { left: r.left, width: r.width, top: r.bottom + 6, maxHeight: Math.min(360, below) });
  }, [open]);

  // Report the selection.
  useEffect(() => {
    let sel: AuthSelection = { input: null, summary: '' };
    if (choice?.kind === 'conn') {
      const c = connections.find((x) => x.id === choice.id);
      if (c) sel = { input: { method: 'pat', connectionId: c.id }, summary: `${providerInfo(c.provider).name} connection ${c.username} (${c.host}${c.org ? `/${c.org}` : ''})` };
    } else if (choice?.kind === 'account') {
      sel = accountReady
        ? { input: { method: 'pat', useAccount: true }, summary: `GitHub account ${account} (signed in)` }
        : { input: { method: 'system' }, summary: `Git sign-in on this computer${account ? ` (${account})` : ''}` };
    } else if (choice?.kind === 'saved-pat') {
      sel = { input: { method: 'pat', useSaved: true }, summary: 'Saved personal access token (encrypted on this computer)' };
    } else if (choice?.kind === 'ssh') {
      const k = choice.key;
      if (!k.encrypted || passphrase)
        sel = {
          input: { method: 'ssh', keySource: 'file', keyHandle: k.handle, passphrase: passphrase || undefined, rememberKeyPath: k.handle !== 'saved' },
          summary: `SSH key ${k.fileName}${k.fingerprint ? ` (${k.fingerprint.slice(0, 20)}…)` : ''}${k.encrypted ? ' + passphrase' : ''}`,
        };
    } else if (choice?.kind === 'app' && githubApp) {
      const keyFields = appKeySaved ? { useSavedKey: true } : appKey ? { keyHandle: appKey.handle } : null;
      if (keyFields)
        sel = {
          input: { method: 'github-app', appId: githubApp.appId, owner: githubApp.owner, repo: githubApp.repo, installationId: githubApp.installationId, tokenMode: 'generate', ...keyFields },
          summary: `GitHub App ${githubApp.appId} → new installation token for ${githubApp.owner}/${githubApp.repo} (revoked after use)`,
        };
    } else if (choice?.kind === 'reg' && remoteOwnerRepo) {
      const a = savedApps.find((x) => x.id === choice.id);
      if (a && regKey?.id === a.id)
        sel = {
          input: { method: 'github-app', appId: a.appId, owner: remoteOwnerRepo.owner, repo: remoteOwnerRepo.repo, tokenMode: 'generate', keyHandle: regKey.handle },
          summary: `GitHub App ${a.name || a.appId} → new installation token for ${remoteOwnerRepo.owner}/${remoteOwnerRepo.repo} (revoked after use)`,
        };
    } else if (choice?.kind === 'none') {
      sel = { input: { method: 'none' }, summary: 'None (local remote)' };
    }
    onChange(sel);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [choice, passphrase, appKey, connections, accountReady, account, githubApp, appKeySaved, savedApps, regKey, remoteOwnerRepo, onChange]);

  const pick = (c: Choice) => {
    if (!sameChoice(choice, c)) setPassphrase('');
    setChoice(c);
    setOpen(false);
    setErr(null);
  };

  const useKeyFile = async () => {
    setOpen(false);
    try {
      const k = await call('ssh:pickKeyFile', {});
      if (!k) return;
      const key: SshKey = { handle: k.handle, fileName: k.fileName, encrypted: k.encrypted, fingerprint: k.fingerprint };
      setPickedFile(key);
      pick({ kind: 'ssh', key });
    } catch (e) {
      setErr(toFriendly(e).message);
    }
  };

  /** From the menu: use the repository's GitHub App; its key is picked from the key folder below. */
  const browseAppKey = async () => {
    pick({ kind: 'app' });
  };

  /** Reads a .pem (from the key folder, or a file dialog) into memory for this action only. */
  const loadAppKey = async (path?: string) => {
    try {
      const k = await (path ? call('github:loadKeyPath', { path }) : call('github:loadKeyFile'));
      if (!k) return;
      if (appKeyRef.current) void call('github:discardKey', { handle: appKeyRef.current }).catch(() => undefined);
      appKeyRef.current = k.handle;
      setAppKey(k);
    } catch (e) {
      setErr(toFriendly(e).message);
    }
  };

  if (options.length === 0) return <div className="banner warn">No sign-in method applies to this repository's remote.</div>;

  const showAccount = accountReady || has('system');
  const showSsh = has('ssh');
  const showApp = has('github-app') && !!githubApp;
  // Saved keys other than the repository's own linked App.
  const regApps = has('github-app') && remoteOwnerRepo ? savedApps.filter((a) => !(githubApp && (githubApp.registryId === a.id || githubApp.appId === a.appId))) : [];
  const acctName = account ?? 'Git sign-in';

  // What the closed trigger shows.
  const conn = choice?.kind === 'conn' ? connections.find((c) => c.id === choice.id) : null;
  const face: { ico: React.ReactNode; title: string; sub: string; mono?: boolean } | null =
    choice?.kind === 'conn' && conn
      ? { ico: <span className="pv-mono sm" style={{ ['--pc' as string]: providerInfo(conn.provider).color }}>{providerInfo(conn.provider).mono}</span>, title: conn.username, sub: `${providerInfo(conn.provider).name} · ${conn.host}` }
      : choice?.kind === 'account'
      ? { ico: <Face login={acctName} size={22} />, title: acctName, sub: accountReady ? 'Signed in' : 'Git sign-in on this computer' }
      : choice?.kind === 'saved-pat'
      ? { ico: <KeyIcon />, title: 'Saved token', sub: 'Token · this repository' }
      : choice?.kind === 'ssh'
      ? { ico: <KeyIcon />, title: choice.key.fileName, sub: `SSH · ${keyType(choice.key)}${choice.key.fingerprint ? ` · ${shortFp(choice.key.fingerprint)}` : ''}`, mono: true }
      : choice?.kind === 'app' && githubApp
      ? { ico: <BotIcon />, title: `${githubApp.owner}/${githubApp.repo}`, sub: `GitHub App · ${githubApp.appId}` }
      : choice?.kind === 'reg' && savedApps.find((a) => a.id === choice.id)
      ? (() => {
          const a = savedApps.find((x) => x.id === choice.id)!;
          return { ico: <BotIcon />, title: a.name || a.slug, sub: `GitHub App · ${a.appId}` };
        })()
      : choice?.kind === 'none'
      ? { ico: <span>○</span>, title: 'No sign-in', sub: 'Local remote' }
      : null;

  const Row = ({ c, ico, title, sub, mono }: { c: Choice; ico: React.ReactNode; title: string; sub: string; mono?: boolean }) => {
    const on = sameChoice(choice, c);
    return (
      <button type="button" role="option" aria-selected={on} className={`sia-row ${on ? 'on' : ''}`}
        onMouseDown={(e) => {
          if (e.button !== 0) return;
          e.preventDefault();
          pick(c);
        }}
        onClick={() => pick(c)}
      >
        <span className="sia-ico">{ico}</span>
        <span className="sia-text">
          <span className={`sia-t ${mono ? 'mono' : ''}`}>{title}</span>
          <span className="sia-s">{sub}</span>
        </span>
        {on && <span className="sia-ok">✓</span>}
      </button>
    );
  };

  const appNeedsKey = choice?.kind === 'app' && !appKeySaved;
  const sshNeedsPass = choice?.kind === 'ssh' && choice.key.encrypted;

  return (
    <div className="sia" ref={rootRef}>
      <div className="sia-label">{asLabel ?? AS_VERB[purpose]}</div>
      <div className="sia-anchor">
      <button ref={triggerRef} type="button" className={`sia-trigger ${open ? 'open' : ''}`} onClick={() => setOpen((o) => !o)} aria-haspopup="listbox" aria-expanded={open}>
        <span className="sia-tile">{face?.ico ?? <KeyIcon />}</span>
        <span className="sia-text">
          <span className={`sia-t ${face?.mono ? 'mono' : ''}`}>{face?.title ?? 'Choose how to sign in'}</span>
          {face && <span className="sia-s">{face.sub}</span>}
        </span>
        <span className="sia-change">{face ? 'Change' : ''}</span>
        <svg className="sia-chev" width="10" height="10" viewBox="0 0 10 10" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" strokeLinejoin="round" aria-hidden>
          <path d="M2.5 3.8 5 6.3l2.5-2.5" />
        </svg>
      </button>

      {open &&
        pos &&
        createPortal(
        <div ref={popRef} className="sia-pop pop-in" role="listbox" style={{ position: 'fixed', left: pos.left, width: pos.width, right: 'auto', top: pos.top, bottom: pos.bottom, maxHeight: pos.maxHeight }}>
          {(showAccount || connections.length > 0) && (
            <>
              <div className="sia-h">Account</div>
              {connections.map((c) => (
                <Row key={c.id} c={{ kind: 'conn', id: c.id }} ico={<span className="pv-mono sm" style={{ ['--pc' as string]: providerInfo(c.provider).color }}>{providerInfo(c.provider).mono}</span>} title={c.username} sub={`${providerInfo(c.provider).name} · ${c.host}`} />
              ))}
              {showAccount && <Row c={{ kind: 'account' }} ico={<Face login={acctName} size={20} />} title={acctName} sub={accountReady ? 'Signed in' : 'Git sign-in on this computer'} />}
              {patSaved && <Row c={{ kind: 'saved-pat' }} ico={<KeyIcon />} title="Saved token" sub="Token · this repository" />}
            </>
          )}
          {showSsh && (
            <>
              <div className="sia-h">SSH keys on this computer</div>
              {sshKeys.map((k) => (
                <Row key={k.handle} c={{ kind: 'ssh', key: k }} ico={<KeyIcon />} title={k.fileName} sub={`${keyType(k)}${k.fingerprint ? ` · ${shortFp(k.fingerprint)}` : ''}${k.handle === 'saved' ? ' · remembered' : ''}`} mono />
              ))}
              <button type="button" className="sia-link" onMouseDown={(e) => e.preventDefault()} onClick={() => void useKeyFile()}>
                <FileIcon /> Browse SSH…
              </button>
            </>
          )}
          {(showApp || regApps.length > 0) && (
            <>
              <div className="sia-h">GitHub App tokens</div>
              {showApp && githubApp && (
                <Row c={{ kind: 'app' }} ico={<BotIcon />} title={savedApps.find((a) => a.id === githubApp.registryId || a.appId === githubApp.appId)?.name || `${githubApp.owner}/${githubApp.repo}`} sub={`App ${githubApp.appId}`} />
              )}
              {regApps.map((a) => (
                <Row key={a.id} c={{ kind: 'reg', id: a.id }} ico={<BotIcon />} title={a.name || a.slug} sub={`App ${a.appId}`} />
              ))}
              {/* With the repository's own App: choose its key file. Otherwise: link an App to this repository first. */}
              {(
                <button type="button" className="sia-link" onMouseDown={(e) => e.preventDefault()} onClick={() => (showApp ? void browseAppKey() : (setOpen(false), repoId && requestAppSetup(repoId)))} title={showApp ? 'Choose the App private key (.pem)' : 'Link a GitHub App to this repository and add its key'}>
                  <FileIcon /> Browse GitHub App token…
                </button>
              )}
            </>
          )}
          {has('none') && <Row c={{ kind: 'none' }} ico={<span>○</span>} title="No sign-in" sub="Local remote" />}
        </div>,
        document.body,
      )}
      </div>

      {sshNeedsPass && (
        <input className="sia-extra" type="password" value={passphrase} onChange={(e) => setPassphrase(e.target.value)} placeholder="Key passphrase" autoComplete="off" spellCheck={false} aria-label="SSH key passphrase" />
      )}
      {appNeedsKey && (
        <div className="sia-extra">
          <AppKeyFiles value={appKeyPath} onPick={(f) => (setAppKeyPath(f.path), void loadAppKey(f.path))} />
        </div>
      )}
      {err && <div className="small sia-err">{err}</div>}
    </div>
  );
}
