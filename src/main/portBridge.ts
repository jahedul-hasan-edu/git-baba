// Parts of the original the Rust port borrows while they still keep state in memory here
// (dialog handles, saved secrets, account sign-ins, GitHub App tokens). Filled in by
// createHandlers; used by sidecar.ts for the `auth` message (see src-tauri/src/ported/auth.rs).
import type { ResolvedAuth, AuthPurpose } from './github/authResolver';

export const portBridge: {
  /** `authFor` for a repository, with the renderer's auth input parsed again here. */
  authFor?: (repoId: string, remoteUrl: string, auth: unknown, purpose: AuthPurpose) => Promise<ResolvedAuth>;
  /** The clone workflow's non-account sign-in (`resolveCloneAuth`), with the auth input parsed again here. */
  resolveClone?: (remoteUrl: string, auth: unknown) => Promise<ResolvedAuth>;
  secretsStatus?: (repoId: string) => { pat: boolean; githubAppKey: boolean };
  /** `ctx.vault.put('ssh-key-path', …)`: a key file found by the port, redeemed here by sign-in. */
  vaultSshKeyPath?: (keyPath: string, ttlMs: number) => string;
  /** `ctx.repos.updateSettings(repoId, { sshKeyPath })`: this process owns repositories.json. */
  setSshKeyPath?: (repoId: string, keyPath: string) => void;
  /** A GitHub App linked to the old repository cannot authenticate the new one (`git:setRemote`). */
  unlinkApp?: (repoId: string) => void;
  /** `resetGpgLocation()`: gpg.program may have changed. */
  resetGpg?: () => void;
  /** `ctx.accounts.upsert(...)` after the port verified an account's token (organisations refreshed). */
  accountUpsert?: (login: string, name: string | null, orgs: string[], apiBaseUrl: string | undefined, method: 'token' | 'browser' | 'ssh') => void;
  /** `ctx.accountSecrets.save(...)`: a token the port verified, remembered like a sign-in. */
  accountSecretSave?: (accountId: string, token: string) => void;
  /** `ctx.vault.take(handle, 'private-key')`: an App key loaded in a dialog. */
  vaultTakeKey?: (handle: string) => string | null;
  /** `ctx.secrets.getGitHubAppKey(repoId)`: the App key saved for a repository. */
  savedAppKey?: (repoId: string) => string | null;
  /** `ctx.tokens.track` / `setResult`: the session list of installation tokens. */
  tokenTrack?: (token: string, meta: Record<string, unknown>) => void;
  tokenResult?: (token: string, revoked: boolean) => void;
} = {};
