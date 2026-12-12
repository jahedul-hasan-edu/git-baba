// Parts of the original the Rust port borrows while they still keep state in memory here
// (dialog handles, saved secrets, account sign-ins, GitHub App tokens). Filled in by
// createHandlers; used by sidecar.ts for the `auth` message (see src-tauri/src/ported/auth.rs).
import type { ResolvedAuth, AuthPurpose } from './github/authResolver';

export const portBridge: {
  /** `authFor` for a repository, with the renderer's auth input parsed again here. */
  authFor?: (repoId: string, remoteUrl: string, auth: unknown, purpose: AuthPurpose) => Promise<ResolvedAuth>;
  secretsStatus?: (repoId: string) => { pat: boolean; githubAppKey: boolean };
} = {};
