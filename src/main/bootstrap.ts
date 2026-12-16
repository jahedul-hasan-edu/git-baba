// Builds the backend (stores, context, IPC handlers, activity notifications) independently of
// the shell, so Electron (index.ts) and the Tauri sidecar (sidecar.ts) start the same code.
import * as fs from 'node:fs';
import * as path from 'node:path';
import { AccountSecretStore, AccountStore } from './accounts/AccountStore';
import { AppRegistry } from './accounts/AppRegistry';
import { AppContext } from './context';
import { createHandlers, type Handlers, type WindowChrome } from './ipc/handlers';
import { runGit } from './git/runner';
import { setSshKeygenBinary, sshKeygenBinary } from './git/sshKeys';
import { setGitExecPathForGpg } from './git/gpg';
import { HistoryStore } from './repositories/HistoryStore';
import { RepoStore } from './repositories/RepoStore';
import { NotificationCenter, type ProviderWatch, type WatchedRepo } from './notifications/NotificationCenter';
import { connectionAuth } from './github/authResolver';
import { detectProvider } from '../shared/providers';
import { repoOwnerAccount } from './accounts/repoAccount';
import { parseRemoteUrl } from './git/remoteUrl';
import type { AppNotification } from '../shared/types';
import { SecretStore, type Encryptor } from './repositories/SecretStore';
import { ProviderConnectionStore } from './providers/ConnectionStore';
import type { HostWindow } from './host';

export interface BackendOptions {
  userData: string;
  encryptor: Encryptor;
  /** Folder (under userData) for encrypted secrets; the Tauri build keeps its own. */
  secretsDir?: string;
  appVersion: string;
  getWindow: () => HostWindow | null;
  chrome?: WindowChrome;
  /** Main → renderer events (gg:progress, gg:notify, gg:term). */
  send: (channel: string, payload: unknown) => void;
  desktop: (items: AppNotification[]) => void;
  desktopSupported: boolean;
  badge?: (unread: number) => void;
}

export function startBackend(opts: BackendOptions): { ctx: AppContext; handlers: Handlers } {
  const { userData, encryptor } = opts;
  const secretsDir = path.join(userData, opts.secretsDir ?? 'secrets');
  const ctx = new AppContext(
    new RepoStore(path.join(userData, 'repositories.json')),
    new SecretStore(secretsDir, encryptor),
    new HistoryStore(path.join(userData, 'history.json')),
    path.join(userData, 'discard-backups'),
    new AccountStore(path.join(userData, 'accounts.json')),
    new AccountSecretStore(path.join(secretsDir, 'accounts'), encryptor),
  );
  // GitHub Apps registered at account level; repositories link to them instead of keeping their own key copy.
  const appRegistry = new AppRegistry(path.join(userData, 'github-apps.json'), path.join(secretsDir, 'apps'), encryptor);
  const repoStore = ctx.repos;
  ctx.appRegistry = appRegistry;
  ctx.providerConnections = new ProviderConnectionStore(path.join(userData, 'provider-connections.json'), path.join(secretsDir, 'providers'), encryptor);
  ctx.secrets.linkedAppKey = (repoId) => {
    const id = repoStore.get(repoId)?.settings.githubApp?.registryId;
    return id ? appRegistry.getKey(id) : null;
  };
  // Live progress for clone / create-repository workflows (one fixed channel, main → renderer only).
  ctx.progress = (event) => opts.send('gg:progress', event);
  const handlers = createHandlers(ctx, opts.getWindow, opts.appVersion, opts.chrome);
  void runGit({ cwd: userData, args: ['--exec-path'] })
    .then((r) => {
      setSshKeygenBinary(sshKeygenBinary(r.stdout.trim()));
      setGitExecPathForGpg(r.stdout.trim());
    })
    .catch(() => undefined);
  // Accounts are remembered by default: adopt sign-ins this PC already has for accounts with none saved.
  void ctx.sessions.rememberDetected().catch(() => undefined);

  // Activity notifications for the repositories of every account and provider connection.
  const appCtx = ctx;
  const remoteCache = new Map<string, { at: number; url: string | null }>();
  const originOf = async (repoId: string): Promise<string | null> => {
    const hit = remoteCache.get(repoId);
    if (hit && Date.now() - hit.at < 5 * 60_000) return hit.url;
    const remotes = await appCtx.git(repoId).git.remotes().catch(() => []);
    const r = remotes.find((x) => x.name === 'origin') ?? remotes[0];
    const url = r?.pushUrl ?? null;
    remoteCache.set(repoId, { at: Date.now(), url });
    return url;
  };
  const center = new NotificationCenter({
    file: path.join(userData, 'notifications.json'),
    activeAccount: () => {
      const id = appCtx.accounts.activeId();
      const a = id ? appCtx.accounts.get(id) : undefined;
      return a ? { id: a.id, login: a.login } : null;
    },
    // Every GitHub account is watched: the account in use follows the open repository, so all of them are yours.
    accounts: () => appCtx.accounts.list().map((a) => ({ id: a.id, login: a.login })),
    // GitLab, Bitbucket, Azure DevOps, Gitea, …: repositories whose server has a connection, read with its token.
    providerWatches: async () => {
      const store = appCtx.providerConnections;
      const conns = store?.all() ?? [];
      if (!store || conns.length === 0) return [];
      const known = store.hostMap();
      const out: ProviderWatch[] = [];
      for (const repo of appCtx.repos.list()) {
        if (!fs.existsSync(repo.path)) continue;
        const url = await originOf(repo.id);
        if (!url) continue;
        const parsed = parseRemoteUrl(url);
        if (parsed.isGitHub) continue;
        const p = detectProvider(url, { resolvedHost: parsed.protocol === 'ssh' ? parsed.host : null, known });
        if (!p || p.id === 'github') continue;
        const c = conns.find((x) => x.provider === p.id && (x.provider === 'azure' ? (x.org ?? '').toLowerCase() === (p.org ?? '').toLowerCase() : x.host === p.host));
        if (!c) continue;
        // A repository and its worktrees share one remote: watch it once.
        if (out.some((w) => w.provider === p.id && w.label.toLowerCase() === p.path.toLowerCase())) continue;
        const git = appCtx.git(repo.id).git;
        const remotes = await git.remotes().catch(() => []);
        const remoteName = (remotes.find((x) => x.name === 'origin') ?? remotes[0])?.name ?? 'origin';
        out.push({
          repo,
          accountId: `conn:${c.id}`,
          login: c.username,
          provider: p.id,
          label: p.path,
          remote: remoteName,
          refs: async () => {
            const auth = connectionAuth({ connections: store }, parsed, url, c.id);
            try {
              return await git.lsRemoteRefs(remoteName, auth.git, auth.transportUrl);
            } finally {
              await auth.cleanup();
            }
          },
          local: (branch) => git.trackingRef(remoteName, branch),
        });
      }
      return out;
    },
    client: async (accountId) => {
      const t = await appCtx.sessions.token(accountId).catch(() => null);
      if (!t) return null;
      try {
        return appCtx.sessions.client(accountId).client;
      } catch {
        return null;
      }
    },
    reposFor: async (accountId) => {
      const out: WatchedRepo[] = [];
      for (const repo of appCtx.repos.list()) {
        if (!fs.existsSync(repo.path)) continue;
        const url = await originOf(repo.id);
        if (!url) continue;
        const parsed = parseRemoteUrl(url);
        if (!parsed.isGitHub || !parsed.owner || !parsed.repo) continue;
        if (repoOwnerAccount(appCtx.accounts, repo, parsed)?.id !== accountId) continue;
        // A repository and its worktrees share one GitHub repository: watch it once.
        if (out.some((w) => w.owner.toLowerCase() === parsed.owner!.toLowerCase() && w.name.toLowerCase() === parsed.repo!.toLowerCase())) continue;
        out.push({ repo, accountId, owner: parsed.owner, name: parsed.repo });
      }
      return out;
    },
    worktrees: async (repoPath) => {
      const r = await runGit({ cwd: repoPath, args: ['worktree', 'list', '--porcelain'] }).catch(() => null);
      return r ? r.stdout : null;
    },
    desktop: opts.desktop,
    emit: (feed) => {
      opts.send('gg:notify', { type: 'feed', feed });
      opts.badge?.(feed.unread);
    },
    desktopSupported: opts.desktopSupported,
  });
  appCtx.notifications = center;
  center.start();
  return { ctx, handlers };
}
