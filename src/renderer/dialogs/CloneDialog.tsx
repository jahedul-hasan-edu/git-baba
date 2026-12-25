import { useCallback, useEffect, useMemo, useRef, useState, type ReactNode } from 'react';
import type { AccountCredentialInput, AccountSummary, AuthInput, CloneState, DirectoryCheck, FriendlyError, RemoteRepoEntry, RepoSummary, SshKeyInput } from '../../shared/types';
import { detectProvider, providerInfo, type RepoProvider } from '../../shared/providers';
import { ProviderMono } from '../components/ProviderMono';
import { useAllAccounts } from '../hooks/useAllAccounts';
import { openAccountsHub } from '../services/accountsHub';
import { AccountCredentialFields } from '../components/AccountCredentialFields';
import { ErrorPanel } from '../components/ErrorPanel';
import { Modal } from '../components/ui/Modal';
import { SshKeyFields } from '../components/SshKeyFields';
import { WorkflowSteps } from '../components/WorkflowSteps';
import { call, onProgress, toFriendly } from '../services/api';
import { timeAgo } from '../services/format';
import { useApp } from '../state/AppState';
import { ConfirmDialog } from '../components/ui/ConfirmDialog';

import { Select } from '../components/Select';
import { SignInAs, signInReady, type SignInDraft } from '../components/SignInAs';
import { Notice } from '../components/ui/Notice';
import { Button } from '../components/ui/Button';
import { Segmented } from '../components/ui/Segmented';
import { Avatar } from '../components/ui/Avatar';
import { Icon } from '../components/ui/Icon';
type Source = 'github' | 'enterprise' | 'url';
type Protocol = 'https' | 'pat' | 'ssh';
type HttpsAuth = 'account' | 'system' | 'connection';
type ListedRepo = RemoteRepoEntry & { cloneUrl?: string };
const ADD = '__add';

interface Target {
  host: string;
  /** "owner" or "group/subgroup" — everything before the repository name. */
  owner: string;
  repo: string;
}

const SLUG_RE = /^[A-Za-z0-9][A-Za-z0-9-]{0,38}\/[A-Za-z0-9._-]{1,100}$/;

/** A repository folder on this computer or a network share: C:\…, /…, \\server\…, file://… */
export function isLocalPath(v: string): boolean {
  return /^[a-zA-Z]:[\\/]/.test(v) || v.startsWith('/') || v.startsWith('\\\\') || /^file:\/\//i.test(v);
}

/** Reads owner/repo, https://host/owner/repo(.git), git@host:owner/repo.git, ssh://git@host[:port]/owner/repo or a local folder. */
function parseTarget(input: string, defaultHost: string | null): Target | null {
  const v = input.trim().replace(/[\\/]+$/, '');
  if (!v) return null;
  if (!defaultHost && isLocalPath(v)) {
    const repo = (v.split(/[\\/]/).pop() ?? '').replace(/\.git$/, '');
    return repo ? { host: 'this computer', owner: '', repo } : null;
  }
  if (defaultHost && SLUG_RE.test(v)) {
    const [owner, repo] = v.split('/');
    return { host: defaultHost, owner, repo: repo.replace(/\.git$/, '') };
  }
  let host = '';
  let path = '';
  const scp = /^[A-Za-z0-9._-]+@([^:/\s]+):(.+)$/.exec(v);
  if (scp) {
    host = scp[1];
    path = scp[2];
  } else {
    try {
      const u = new URL(v);
      if (!['https:', 'http:', 'ssh:'].includes(u.protocol)) return null;
      host = u.hostname;
      path = u.pathname.replace(/^\/+/, '');
    } catch {
      return null;
    }
  }
  const parts = path.replace(/\.git$/, '').split('/').filter(Boolean);
  if (parts.length < 2) return null;
  return { host: host.toLowerCase(), owner: parts.slice(0, -1).join('/'), repo: parts[parts.length - 1] };
}

function hostOfAccount(a: AccountSummary): string {
  if (!a.apiBaseUrl) return 'github.com';
  try {
    const h = new URL(a.apiBaseUrl).hostname.toLowerCase();
    return h === 'api.github.com' ? 'github.com' : h;
  } catch {
    return 'github.com';
  }
}

function cleanHost(v: string): string {
  return v.trim().replace(/^https?:\/\//i, '').replace(/\/.*$/, '').toLowerCase();
}


function nodeParent(p: string): string {
  const i = Math.max(p.lastIndexOf('\\'), p.lastIndexOf('/'));
  return i > 0 ? p.slice(0, i) : p;
}

function mask(v: string): string {
  return v.length <= 8 ? '••••••••' : `${v.slice(0, 4)}••••${v.slice(-4)}`;
}

const PARENT_KEY = 'gitbaba.clone.parent';
function readLastParent(): string {
  try {
    return localStorage.getItem(PARENT_KEY) ?? '';
  } catch {
    return '';
  }
}
function writeLastParent(p: string): void {
  try {
    localStorage.setItem(PARENT_KEY, p);
  } catch {
    // per-viewer convenience only
  }
}

function Req({ show, children }: { show: boolean; children: React.ReactNode }) {
  return show ? <div className="field-hint">{children}</div> : null;
}

/** Clone: source (GitHub.com / Enterprise / URL) → protocol (HTTPS / PAT / SSH) → authenticate → clone → verify → add. */
/** The clone address for another provider: the pasted one when it already uses the transport, else derived. */
function providerCloneUrl(p: RepoProvider, transport: 'https' | 'ssh', pasted: string, pastedIsSsh: boolean, pastedIsHttps: boolean): string {
  if ((transport === 'ssh' && pastedIsSsh) || (transport === 'https' && pastedIsHttps)) return pasted;
  if (transport === 'https') return p.web ? (p.id === 'azure' ? p.web : p.id === 'codecommit' ? `https://${p.host}/v1/repos/${p.path}` : `${p.web}.git`) : pasted;
  if (p.id === 'azure' && p.org && p.project) return `git@ssh.dev.azure.com:v3/${p.org}/${p.project}/${p.path.split('/').pop()}`;
  if (p.id === 'codecommit') return `ssh://${p.host}/v1/repos/${p.path}`;
  return `git@${p.host}:${p.path}.git`;
}

export function CloneDialog({ onClose, onCloned, initialRepository, from: fromProp }: { onClose: () => void; onCloned: (r: RepoSummary) => void; initialRepository?: string; /** Preselect the account to clone from (`gh:<id>` / `conn:<id>` / 'url'). */ from?: string }) {
  const { accounts, activeAccount, repos: appRepos, toast } = useApp();
  const [source, setSource] = useState<Source>('url');
  const [enterpriseHost, setEnterpriseHost] = useState('');
  const [typedRepository, setTypedRepository] = useState(initialRepository ?? '');
  // GitHub.com tab: browse the account's repositories instead of typing one.
  const [remoteRepos, setRemoteRepos] = useState<ListedRepo[] | null>(null);
  const [loadingRepos, setLoadingRepos] = useState(false);
  const [picked, setPicked] = useState<string | null>(null);
  const [signIn, setSignIn] = useState<SignInDraft>({ commit: 'account', others: 'account' });
  const [destPath, setDestPath] = useState(readLastParent);
  const [destCheck, setDestCheck] = useState<DirectoryCheck | null>(null);
  const [folder, setFolder] = useState('');
  const [folderTouched, setFolderTouched] = useState(false);
  const [protocol, setProtocol] = useState<Protocol>('https');
  const [httpsAuth, setHttpsAuth] = useState<HttpsAuth>('account');
  const [accountId, setAccountId] = useState<string | null>(null);
  const [credential, setCredential] = useState<AccountCredentialInput | null>(null);
  const onCred = useCallback((c: AccountCredentialInput | null) => setCredential(c), []);
  const [patUser, setPatUser] = useState('');
  const [patToken, setPatToken] = useState('');
  const [showToken, setShowToken] = useState(false);
  const [ssh, setSsh] = useState<{ input: SshKeyInput | null; summary: string }>({ input: null, summary: '' });
  const onSsh = useCallback((input: SshKeyInput | null, summary: string) => setSsh({ input, summary }), []);
  const [authKey, setAuthKey] = useState(0);
  const [attempted, setAttempted] = useState(false);
  const [state, setState] = useState<CloneState | null>(null);
  const [error, setError] = useState<FriendlyError | null>(null);
  const [busy, setBusy] = useState(false);
  const [confirmRemove, setConfirmRemove] = useState(false);
  // Other providers (GitLab, Bitbucket, Azure DevOps, CodeCommit, Gitea, any Git server): their own sign-ins.
  const { all: everyAccount, connections } = useAllAccounts();
  const [connId, setConnId] = useState<string | null>(null);
  // "Clone from": one chip per account (any provider) plus "Any URL". It sets the source and the sign-in together.
  const [from, setFrom] = useState<string>(() => fromProp ?? (initialRepository ? 'url' : activeAccount ? `gh:${activeAccount.id}` : 'url'));
  const pickFrom = useCallback(
    (k: string) => {
      setFrom(k);
      if (k === 'url') return setSource('url');
      const a = everyAccount.find((x) => x.key === k);
      if (!a) return;
      setProtocol('https');
      if (a.kind === 'github') {
        if (a.host === 'github.com') setSource('github');
        else {
          setSource('enterprise');
          setEnterpriseHost(a.host);
        }
        setAccountId(a.id);
        setHttpsAuth('account');
      } else {
        setSource('url');
        setConnId(a.id);
        setHttpsAuth('connection');
      }
    },
    [everyAccount],
  );
  /** An account was chosen: its repositories are listed to pick from (GitHub through its sign-in, others through their connection). */
  const ghList = from.startsWith('gh:');
  const connList = from.startsWith('conn:');
  const repository = ghList ? (picked ?? '') : typedRepository;
  // Apply the starting choice once the accounts are known.
  const fromApplied = useRef(false);
  useEffect(() => {
    if (fromApplied.current) return;
    if (from !== 'url' && !everyAccount.some((a) => a.key === from)) return;
    fromApplied.current = true;
    pickFrom(from);
  }, [everyAccount, from, pickFrom]);

  /** Accounts grouped by provider and server, like Create's "Create on". */
  const fromGroups = useMemo(() => {
    const g: Record<string, typeof everyAccount> = {};
    for (const a of everyAccount) (g[`${providerInfo(a.provider).name} · ${a.host}${a.org ? `/${a.org}` : ''}`] ??= []).push(a);
    return g;
  }, [everyAccount]);

  const defaultHost = source === 'github' ? 'github.com' : source === 'enterprise' ? cleanHost(enterpriseHost) || null : null;
  const target = useMemo(() => parseTarget(repository, defaultHost), [repository, defaultHost]);
  const host = target?.host ?? defaultHost;
  const hostAccounts = (accounts?.accounts ?? []).filter((a) => host && hostOfAccount(a) === host);
  const account = hostAccounts.find((a) => a.id === accountId) ?? null;

  // Keep the chosen account valid for the current host.
  useEffect(() => {
    if (account) return;
    const pick = hostAccounts.find((a) => a.id === activeAccount?.id) ?? hostAccounts[0] ?? null;
    setAccountId(pick?.id ?? null);
    if (!pick && httpsAuth === 'account') setHttpsAuth('system');
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [host, accounts]);

  // Folder name follows the repository until the user edits it (always, on the GitHub.com tab).
  useEffect(() => {
    if (!folderTouched || ghList || connList) setFolder(target?.repo ?? '');
  }, [target?.repo, folderTouched, ghList, connList]);

  // Destination: the folder used last time, otherwise the drive root of this computer.
  useEffect(() => {
    if (destPath) return;
    call('clone:resolveFolder', {})
      .then((d) => setDestPath((cur) => cur || d.path))
      .catch(() => undefined);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);

  // Live check of the typed destination.
  useEffect(() => {
    if (!destPath.trim() || state) {
      setDestCheck(null);
      return;
    }
    let stale = false;
    const t = setTimeout(() => {
      call('clone:resolveFolder', { path: destPath })
        .then((d) => !stale && setDestCheck(d))
        .catch(() => !stale && setDestCheck({ path: destPath, exists: false, isDirectory: false, selectionId: null }));
    }, 250);
    return () => {
      stale = true;
      clearTimeout(t);
    };
  }, [destPath, state]);

  // A different account or tab means a different list.
  useEffect(() => {
    setRemoteRepos(null);
    setPicked(null);
    if (from.startsWith('conn:')) setTypedRepository('');
  }, [accountId, source, from]);

  // A remembered account signs in without typing (as when creating).
  useEffect(() => {
    if (ghList && account?.remembered) setCredential({ accountId: account.id, useRemembered: true });
  }, [ghList, account?.id, account?.remembered]);

  const loadRepos = useCallback(async () => {
    const connId = from.startsWith('conn:') ? from.slice(5) : null;
    if (!connId && !credential) return;
    setLoadingRepos(true);
    setError(null);
    try {
      if (connId) setRemoteRepos(await call('providers:repos', { id: connId }));
      else setRemoteRepos((await call('clone:listRepos', { credential: credential! })).repos);
    } catch (err) {
      setError(toFriendly(err));
    } finally {
      setLoadingRepos(false);
    }
  }, [credential, from]);

  // A remembered credential needs no typing, so the list can load straight away.
  useEffect(() => {
    if (remoteRepos !== null || loadingRepos || locked) return;
    if (connList || (ghList && credential?.useRemembered && credential.accountId === accountId)) void loadRepos();
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [from, ghList, connList, credential?.useRemembered, credential?.accountId, accountId, remoteRepos]);

  useEffect(
    () =>
      onProgress((e) => {
        if (e.kind === 'clone') setState((cur) => (cur && cur.workflowId === e.state.workflowId ? e.state : cur));
      }),
    [],
  );

  // A pasted URL that already uses the chosen transport is cloned as-is (keeps custom ports and paths).
  const pasted = repository.trim();
  const pastedIsSsh = /^ssh:\/\//i.test(pasted) || /^[A-Za-z0-9._-]+@[^:/\s]+:/.test(pasted);
  const pastedIsHttps = /^https?:\/\//i.test(pasted);
  const local = source === 'url' && !!target && isLocalPath(pasted);
  // A pasted git@… / ssh:// address means SSH; a pasted https:// address means HTTPS. Follow it.
  useEffect(() => {
    if (state) return;
    if (pastedIsSsh) setProtocol('ssh');
    else if (pastedIsHttps) setProtocol((p) => (p === 'ssh' ? 'https' : p));
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [pastedIsSsh, pastedIsHttps]);
  const knownHosts = useMemo(() => Object.fromEntries(connections.map((c) => [c.host, c.provider])), [connections]);
  const prov = source === 'url' && !local && pasted ? detectProvider(pasted, { known: knownHosts }) : null;
  const other = prov && prov.id !== 'github' ? prov : null;
  const otherInfo = other ? providerInfo(other.id) : null;
  const otherConns = other ? connections.filter((c) => c.provider === other.id && (other.id === 'azure' ? (c.org ?? '').toLowerCase() === (other.org ?? '').toLowerCase() : c.host === other.host)) : [];
  const conn = otherConns.find((c) => c.id === connId) ?? null;
  // On another provider, HTTPS signs in with its connection when there is one (else the system's Git sign-in).
  useEffect(() => {
    if (!other || state) return;
    setConnId((cur) => (otherConns.some((c) => c.id === cur) ? cur : otherConns[0]?.id ?? null));
    setHttpsAuth(otherConns.length ? 'connection' : 'system');
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [other?.id, other?.host, other?.org, otherConns.length]);
  const cloneUrl = !target ? '' : local ? pasted : other ? providerCloneUrl(other, protocol === 'ssh' ? 'ssh' : 'https', pasted, pastedIsSsh, pastedIsHttps) : (protocol === 'ssh' && pastedIsSsh) || (protocol !== 'ssh' && pastedIsHttps) ? pasted : protocol === 'ssh' ? `git@${target.host}:${target.owner}/${target.repo}.git` : `https://${target.host}/${target.owner}/${target.repo}.git`;

  const auth: { kind: 'account'; credential: AccountCredentialInput } | { kind: 'other'; input: AuthInput; summary: string } | null = local
    ? { kind: 'other', input: { method: 'none' }, summary: 'None needed — a folder on this computer' }
    : protocol === 'https'
      ? httpsAuth === 'connection'
        ? conn
          ? { kind: 'other', input: { method: 'pat', connectionId: conn.id }, summary: `${providerInfo(conn.provider).name} · ${conn.username}` }
          : null
        : httpsAuth === 'account'
        ? credential && account
          ? { kind: 'account', credential }
          : null
        : { kind: 'other', input: { method: 'system' }, summary: 'Your existing Git credentials (credential manager)' }
      : protocol === 'pat'
        ? patToken.trim()
          ? { kind: 'other', input: { method: 'pat', token: patToken.trim(), username: patUser.trim() || undefined }, summary: `Personal access token ${mask(patToken.trim())}${patUser.trim() ? ` as ${patUser.trim()}` : ''}` }
          : null
        : ssh.input
          ? { kind: 'other', input: { method: 'ssh', ...ssh.input }, summary: ssh.summary }
          : null;

  // Everything still missing, in the order the user meets it.
  const missing: { id: string; text: string }[] = [];
  if (source === 'enterprise' && !cleanHost(enterpriseHost)) missing.push({ id: 'host', text: 'Enterprise server address' });
  if (ghList || connList) {
    if (!repository.trim()) missing.push({ id: 'repo', text: remoteRepos ? 'Pick a repository' : 'Sign in to list repositories' });
  } else if (!repository.trim()) missing.push({ id: 'repo', text: 'Repository' });
  else if (!target) missing.push({ id: 'repo', text: 'A valid repository (owner/name or a clone URL)' });
  if (!ghList && !folder.trim()) missing.push({ id: 'folder', text: 'Folder name' });
  if (!state) {
    if (!destPath.trim()) missing.push({ id: 'dest', text: 'Destination folder' });
    if (ghList && !signInReady(signIn)) missing.push({ id: 'signin', text: 'Sign in as' });
    else if (destCheck && destCheck.exists && !destCheck.isDirectory) missing.push({ id: 'dest', text: 'Destination is a file, not a folder' });
  }
  if (!auth) {
    missing.push({
      id: 'auth',
      text:
        protocol === 'https' ? (other ? `A ${otherInfo!.name} sign-in` : account ? `Token for ${account.login}` : 'A GitHub account for this server') : protocol === 'pat' ? 'Personal access token' : 'SSH key',
    });
  }
  const isMissing = (id: string) => missing.some((m) => m.id === id);
  const flag = (id: string) => attempted && isMissing(id);

  const browse = async () => {
    try {
      const p = await call('dialog:pickDirectory', { purpose: 'clone-parent' });
      if (p) setDestPath(p.path);
    } catch (err) {
      setError(toFriendly(err));
    }
  };

  const clonedKeys = useMemo(() => new Set(appRepos.filter((r) => r.github).map((r) => `${r.github!.owner}/${r.github!.repo}`.toLowerCase())), [appRepos]);
  const available = useMemo(() => (remoteRepos ?? []).filter((r) => !clonedKeys.has(r.fullName.toLowerCase())), [remoteRepos, clonedKeys]);
  const listValue = ghList ? (picked ?? '') : (remoteRepos?.find((r) => r.cloneUrl === typedRepository)?.fullName ?? '');

  const authenticateAndClone = async () => {
    setAttempted(true);
    if (missing.length || !auth || !target) return;
    setBusy(true);
    setError(null);
    try {
      let s = state;
      if (!s || s.phase === 'cancelled') {
        // Typed paths are registered (and created when missing) just before use.
        const dest = await call('clone:resolveFolder', { path: destPath, register: true, create: true });
        if (!dest.selectionId) throw new Error(`${dest.path} is not a folder.`);
        writeLastParent(dest.path);
        s = await call('clone:start', {
          input: { selectionId: dest.selectionId, folderName: folder.trim(), repository: cloneUrl, accountId: auth.kind === 'account' ? auth.credential.accountId : null },
        });
        setState(s);
      }
      const next = await call('clone:authenticate', auth.kind === 'account' ? { workflowId: s.workflowId, credential: auth.credential } : { workflowId: s.workflowId, auth: auth.input });
      setState(next);
      setPatToken('');
      setAuthKey((k) => k + 1);
      if (next.phase === 'done' && next.repo) {
        let repo = next.repo;
        const want = from.startsWith('gh:') ? from.slice(3) : null;
        if (want && repo.github && repo.account?.id !== want) repo = await call('repo:setAccount', { repoId: repo.id, accountId: want }).catch(() => repo);
        // The chosen sign-in for each action, saved as the repository's own (as when creating).
        if (want) {
          try {
            if (signIn.others === 'ssh' && signIn.sshPub) await call('ssh:useForRepo', { repoId: repo.id, pubPath: signIn.sshPub });
            await call('repo:updateSettings', { repoId: repo.id, settings: { signIn: { commit: signIn.commit, others: signIn.others, appKeyPath: signIn.others === 'app' ? signIn.appKeyPath : undefined, appId: signIn.others === 'app' ? signIn.appId : undefined } } });
          } catch (err) {
            toast(`Sign-in settings not saved: ${toFriendly(err).message}`, 'warning');
          }
        }
        toast(`Cloned ${repo.name}`);
        onCloned(repo);
      }
    } catch (err) {
      setError(toFriendly(err));
    } finally {
      setBusy(false);
    }
  };

  const cancel = async () => {
    if (!state) return;
    try {
      setState(await call('clone:cancel', { workflowId: state.workflowId }));
    } catch (err) {
      setError(toFriendly(err));
    }
  };

  const running = state?.phase === 'running';
  const done = state?.phase === 'done';
  const locked = !!state;
  const showSetup = !state || state.phase === 'awaiting-auth';
  const tokenUrl = host && host !== 'github.com' ? `https://${host}/settings/tokens/new?scopes=repo&description=Git%20Baba` : 'https://github.com/settings/tokens/new?scopes=repo&description=Git%20Baba';
  const sshUrl = host && host !== 'github.com' ? `https://${host}/settings/ssh/new` : 'https://github.com/settings/ssh/new';
  const open = (url: string) => void call('shell:openExternal', { url }).catch(() => undefined);

  return (
    <Modal
      title="Clone repository"
      size="md"
      onClose={onClose}
      busy={busy || running}
      working={state?.phase === 'cancelled' ? 'Stopping the clone' : `Cloning ${target ? (local ? target.repo : `${target.owner}/${target.repo}`) : 'the repository'}`}
      progress={running && state?.progress?.percent != null ? state.progress.percent / 100 : undefined}
      stop={running ? { label: 'Cancel clone', run: () => void cancel() } : undefined}
      footer={
        done ? (
          <button className="btn primary" onClick={onClose}>
            Done
          </button>
        ) : (
          <>
            {state?.leftoverFolder && (
              <button className="btn danger" onClick={() => setConfirmRemove(true)}>
                Remove partial folder…
              </button>
            )}
            {attempted && missing.length > 0 && (
              <span className="small text-danger ellipsis" title={missing.map((m) => m.text).join('\n')}>
                Needs: {missing.map((m) => m.text).join(' · ')}
              </span>
            )}
            <span className="spacer" />
            <button className="btn cancel" onClick={onClose} disabled={busy}>
              {state?.phase === 'cancelled' || state?.phase === 'failed' ? 'Close' : 'Cancel'}
            </button>
            {state?.phase !== 'failed' && state?.phase !== 'cancelled' ? (
              <Button
                variant="main"
                busy={busy}
                onClick={authenticateAndClone}
                title={missing.length ? `Still needed:\n${missing.map((m) => `• ${m.text}`).join('\n')}` : undefined}
              >
                {state ? 'Retry authentication' : 'Clone'}
              </Button>
            ) : (
              <button
                className="btn primary"
                title={state?.leftoverFolder ? 'Remove the incomplete folder first, or use another folder name' : undefined}
                onClick={() => {
                  setState(null);
                  setError(null);
                  setAttempted(false);
                  setAuthKey((k) => k + 1);
                }}
              >
                Start over
              </button>
            )}
          </>
        )
      }
    >
      <div className="repo-modal">
      {error && <ErrorPanel error={error} />}

      {showSetup && (
        <>
          {/* Same layout as Create: where from, its sign-in, the repository, how to sign in, where to save. */}
          <div className="field">
            <label>Clone from</label>
            <Select
              kind="account"
              value={from}
              onChange={(e) => (e.target.value === ADD ? openAccountsHub() : pickFrom(e.target.value))}
              disabled={locked}
              aria-label="Clone from"
            >
              {Object.entries(fromGroups).map(([group, list]) => (
                <optgroup key={group} label={group}>
                  {list.map((a) => (
                    <option key={a.key} value={a.key} data-desc={a.kind === 'github' ? (accounts?.accounts.find((x) => x.id === a.id)?.remembered ? 'Signed in' : 'Sign in once') : 'Connected'}>
                      {a.login}
                    </option>
                  ))}
                </optgroup>
              ))}
              <optgroup label="Other">
                <option value="url" data-icon="link">
                  Any URL
                </option>
              </optgroup>
              <option value={ADD} data-icon="plus">
                Add account…
              </option>
            </Select>
          </div>

          {ghList && account && !account.remembered && (
            <div className={`field ${flag('auth') ? 'invalid' : ''}`}>
              <label>Sign in · {account.login}</label>
              <AccountCredentialFields key={`${authKey}-${account.id}`} account={account} encryptionAvailable={!!accounts?.encryptionAvailable} purpose="list and clone your repositories" onChange={onCred} />
            </div>
          )}

          {ghList || connList ? (
            <div className={`field ${flag('repo') ? 'invalid' : ''}`}>
              <label>Repository</label>
              <div className="cl-pick">
                <Select
                  searchable
                  value={listValue}
                  onChange={(e) => {
                    const r = remoteRepos?.find((x) => x.fullName === e.target.value);
                    if (!r) return;
                    if (ghList) setPicked(r.fullName);
                    else setTypedRepository(r.cloneUrl ?? '');
                  }}
                  disabled={locked || !remoteRepos}
                  placeholder={loadingRepos ? 'Loading repositories…' : remoteRepos ? (available.length ? `Choose from ${available.length} repositories` : 'Nothing left to clone') : 'Sign in to list repositories'}
                  aria-label="Repository"
                >
                  {available.map((r) => (
                    <option key={r.fullName} value={r.fullName} data-icon={r.private ? 'lock' : 'globe'} data-desc={[r.description, r.fork ? 'fork' : '', r.archived ? 'archived' : '', r.updatedAt ? timeAgo(r.updatedAt) : ''].filter(Boolean).join(' · ') || undefined}>
                      {r.fullName}
                    </option>
                  ))}
                </Select>
                <Button
                  onClick={() => void loadRepos()}
                  disabled={locked || loadingRepos || (ghList && (!credential || credential.accountId !== accountId))}
                  title={remoteRepos ? 'Reload repositories' : 'Load repositories'}
                  aria-label="Load repositories"
                  icon={<Icon name="refresh" />}
                />
              </div>
              {ghList && hostAccounts.length === 0 && <Req show>No account for this server.</Req>}
            </div>
          ) : (
                <div className={`field ${flag('repo') ? 'invalid' : ''}`}>
                  <label>Repository</label>
                  <input
                    value={typedRepository}
                    onChange={(e) => setTypedRepository(e.target.value)}
                    placeholder={source === 'url' ? (from.startsWith('conn:') ? `https://${everyAccount.find((a) => a.key === from)?.host ?? 'host'}/group/repository` : 'Paste a clone URL or folder path') : 'owner/repository'}
                    autoFocus
                    spellCheck={false}
                    disabled={locked}
                  />
                  <Req show={flag('repo') && !!typedRepository.trim()}>Not a repository address.</Req>
                  {target && (
                    <div className="clone-target">
                      {local ? (
                        <>
                          <Icon name="folder" size={14} /> Folder on this computer · <strong>{target.repo}</strong>
                        </>
                      ) : (
                        <>
                          {target.host} · <strong>{target.owner}/{target.repo}</strong>
                        </>
                      )}
                    </div>
                  )}
                </div>
          )}

          {ghList && account && (
            <div className={`field ${flag('signin') ? 'invalid' : ''}`}>
              <label>Sign in as</label>
              <SignInAs value={signIn} onChange={setSignIn} account={account.login} />
            </div>
          )}

          <div className={`field ${flag('dest') || flag('folder') ? 'invalid' : ''}`}>
            <label>Save to</label>
            <div className="clone-dest">
              <span className="clone-dest-ico" aria-hidden><Icon name="folder" size={14} /></span>
              <input
                className="clone-dest-parent mono"
                value={state?.summary.destination ? nodeParent(state.summary.destination) : destPath}
                onChange={(e) => setDestPath(e.target.value)}
                placeholder="C:\\Workspace"
                spellCheck={false}
                disabled={locked}
              />
              <span className="clone-dest-sep">/</span>
              <input
                className="clone-dest-folder mono"
                value={folder}
                onChange={(e) => {
                  setFolder(e.target.value);
                  setFolderTouched(true);
                }}
                placeholder="folder"
                spellCheck={false}
                disabled={locked || ghList}
                style={{ width: `${Math.min(28, Math.max(7, folder.length + 2))}ch` }}
              />
              <button className="clone-dest-btn" onClick={browse} disabled={locked} title="Choose folder">
                …
              </button>
            </div>
            {destCheck && !state && destCheck.exists && !destCheck.isDirectory && <div className="field-hint">That path is a file.</div>}
            {destCheck && !state && !destCheck.exists && destPath.trim() && <div className="small text-warn mt-xs">New folder — will be created.</div>}
          </div>

          {/* 2. How to authenticate */}
          {from !== 'url' ? null : local ? (
            <Notice tone="info">
              Local folder — no sign-in needed.
            </Notice>
          ) : (
          <div className="clone-section">
            <Segmented
              className="mb"
              label="Authentication"
              value={protocol}
              onChange={setProtocol}
              disabled={locked}
              options={(
                [
                  ['https', 'HTTPS', <Icon name="lock" />],
                  ['pat', otherInfo?.connect ? otherInfo.connect.tokenName : 'Token', <Icon name="key" />],
                  ['ssh', 'SSH', <Icon name="key" />],
                ] as [Protocol, string, ReactNode][]
              ).map(([value, label, ico]) => ({
                value,
                label: (
                  <>
                    <span aria-hidden>{ico}</span> {label}
                  </>
                ),
              }))}
            />

            <div className={`auth-panel ${flag('auth') ? 'invalid' : ''}`}>
              {protocol === 'https' && other && otherInfo && (
                <div className="cl-prov">
                  <div className="cl-prov-head">
                    <ProviderMono id={other.id} size={28} />
                    <span className="grow">
                      <strong>{otherInfo.name}</strong> <span className="muted small">{other.host}</span>
                    </span>
                  </div>
                  <div className="cl-prov-opts">
                    {otherConns.map((c) => (
                      <button key={c.id} className={`cl-prov-opt ${httpsAuth === 'connection' && connId === c.id ? 'on' : ''}`} onClick={() => (setHttpsAuth('connection'), setConnId(c.id))} disabled={locked}>
                        <Avatar name={c.username} size={28} />
                        <span className="ellipsis">{c.username}</span>
                        <i><Icon name="ok" size={14} /></i>
                      </button>
                    ))}
                    {otherInfo.connect && (
                      <button className="cl-prov-opt add" onClick={() => openAccountsHub(other.id)} disabled={locked}>
                        <span className="cl-av"><Icon name="plus" size={14} /></span>
                        <span>Connect</span>
                      </button>
                    )}
                    <button className={`cl-prov-opt ${httpsAuth === 'system' ? 'on' : ''}`} onClick={() => setHttpsAuth('system')} disabled={locked} title={other.id === 'codecommit' ? 'Your AWS CLI credential helper' : 'The Git credential manager on this computer'}>
                      <span className="cl-av">{other.id === 'codecommit' ? <Icon name="cloud" size={14} /> : <Icon name="settings" size={14} />}</span>
                      <span>{other.id === 'codecommit' ? 'AWS CLI' : 'This computer'}</span>
                    </button>
                  </div>
                </div>
              )}
              {protocol === 'https' && !other && (
                <>
                  <Segmented
                    className="mb"
                    label="Sign in with"
                    value={httpsAuth}
                    onChange={setHttpsAuth}
                    disabled={locked}
                    options={[
                      { value: 'account', label: 'Account' },
                      { value: 'system', label: 'This computer' },
                    ]}
                  />
                  {httpsAuth === 'account' &&
                    (hostAccounts.length === 0 ? (
                      <Notice tone="info">
                        No account for <strong>{host ?? 'this server'}</strong> — use a <a onClick={() => setProtocol('pat')}>token</a> or <a onClick={() => setHttpsAuth('system')}>this computer</a>.
                      </Notice>
                    ) : source === 'github' ? (
                      <p className="small muted">
                        {credential && credential.accountId === accountId ? (
                          <><Icon name="ok" size={14} /> {account?.login}</>
                        ) : (
                          <>Sign in as <strong>{account?.login}</strong> above.</>
                        )}
                      </p>
                    ) : (
                      <>
                        {hostAccounts.length > 1 && (
                          <div className="field">
                            <label>
                              Account <span className="req">*</span>
                            </label>
                            <Select kind="account" value={accountId ?? ''} onChange={(e) => setAccountId(e.target.value)} disabled={locked}>
                              {hostAccounts.map((a) => (
                                <option key={a.id} value={a.id}>
                                  {a.login}
                                  {a.active ? ' (default)' : ''}
                                </option>
                              ))}
                            </Select>
                          </div>
                        )}
                        {account && <AccountCredentialFields key={`${authKey}-${account.id}`} account={account} encryptionAvailable={!!accounts?.encryptionAvailable} purpose="verify access and clone" onChange={onCred} />}
                      </>
                    ))}
                  {httpsAuth === 'system' && (
                    <p className="small muted">Uses the Git sign-in already on this computer.</p>
                  )}
                </>
              )}

              {protocol === 'pat' && (
                <>
                  <div className="grid-2">
                    <div className={`field ${flag('auth') ? 'invalid' : ''}`}>
                      <label>Token</label>
                      <div className="row">
                        <input
                          className="grow mono"
                          type={showToken ? 'text' : 'password'}
                          value={patToken}
                          onChange={(e) => setPatToken(e.target.value)}
                          placeholder={otherInfo ? `${otherInfo.name} ${otherInfo.connect?.tokenName.toLowerCase() ?? 'token'}` : 'ghp_… or github_pat_…'}
                          autoComplete="off"
                          spellCheck={false}
                          disabled={busy}
                        />
                        <button type="button" className="btn sm ghost" onClick={() => setShowToken((s) => !s)} title={showToken ? 'Hide token' : 'Show token'}>
                          {showToken ? <Icon name="eye-off" size={14} /> : <Icon name="eye" size={14} />}
                        </button>
                      </div>
                      
                    </div>
                    <div className="field">
                      <label>Username <span className="muted">· optional</span></label>
                      <input value={patUser} onChange={(e) => setPatUser(e.target.value)} placeholder={otherInfo ? (otherInfo.connect?.gitUsername ?? 'your username') : 'your GitHub login'} spellCheck={false} disabled={busy} />
                    </div>
                  </div>
                  <div className="row small">
                    <span className="grow" />
                    <a onClick={() => open(tokenUrl)}>New token <Icon name="external" size={14} /></a>
                  </div>
                </>
              )}

              {protocol === 'ssh' && (
                <>
                  <SshKeyFields key={authKey} savedKey={null} onChange={onSsh} />
                  <div className="row small mt">
                    <span className="grow" />
                    <a onClick={() => open(sshUrl)}>Add key on {host ?? 'GitHub'} <Icon name="external" size={14} /></a>
                  </div>
                </>
              )}
            </div>
          </div>
          )}


          <div className={`cr-preview ${missing.length ? '' : 'ready'}`}>
            <span className="cr-preview-ico" aria-hidden>
              {local ? <Icon name="folder" size={14} /> : available.find((r) => r.fullName === listValue)?.private ? <Icon name="lock" size={14} /> : <Icon name="globe" size={14} />}
            </span>
            <span className="grow ellipsis">
              <strong>{target ? (local ? target.repo : `${target.owner}/${target.repo}`) : 'repository'}</strong>
              <span className="mono small muted"> → {destPath ? `${destPath.replace(/[\\/]+$/, '')}\\${folder || 'folder'}` : 'folder'}</span>
            </span>
            <span className={`cr-preview-dot ${missing.length ? '' : 'ok'}`} />
          </div>
        </>
      )}

      {state && (
        <>
          {state.phase !== 'awaiting-auth' && (
            <div className="clone-run-head">
              <span className={`clone-run-dot ${state.phase}`} />
              <strong className="ellipsis">{state.summary.repository}</strong>
              <span className="mono small muted ellipsis grow" title={state.summary.destination}>
                → {state.summary.destination}
              </span>
            </div>
          )}
          {state.progress && (
            <div className="card">
              <div className="row small">
                <span className="grow">{state.progress.text}</span>
                {state.progress.percent !== null && <strong>{state.progress.percent}%</strong>}
              </div>
              {state.progress.percent !== null && (
                <div className="progress">
                  <div className="progress-bar" style={{ width: `${state.progress.percent}%` }} />
                </div>
              )}
            </div>
          )}
          {done && state.repo && (
            <Notice tone="ok">
              <strong>{state.repo.name}</strong> cloned.
            </Notice>
          )}
          {state.phase === 'cancelled' && (
            <Notice tone="info">
              Cancelled.{state.leftoverFolder ? ` Partial folder left at ${state.leftoverFolder}.` : ''}
            </Notice>
          )}
          <WorkflowSteps steps={state.steps} onReviewAuth={() => setAuthKey((k) => k + 1)} />
        </>
      )}
      {confirmRemove && state?.leftoverFolder && (
        <ConfirmDialog
          title="Remove incomplete clone folder"
          danger
          explanation={<>Deletes the folder created by this interrupted clone.</>}
          impact={`${state.leftoverFolder} and everything in it will be deleted. It did not exist before this clone started.`}
          affected={[state.leftoverFolder]}
          confirmLabel="Delete folder"
          working="Deleting the folder"
          onCancel={() => setConfirmRemove(false)}
          onConfirm={async () => {
            try {
              setState(await call('clone:removeLeftover', { workflowId: state.workflowId, confirmed: true }));
            } catch (err) {
              setError(toFriendly(err));
            }
            setConfirmRemove(false);
          }}
        />
      )}
      </div>
    </Modal>
  );
}
