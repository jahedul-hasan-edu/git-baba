import { useEffect, type ReactNode } from 'react';
import type { Decorator } from '@storybook/react-vite';
import { mocked } from 'storybook/test';
import type { ApiMap, Channel, UpdateCheck } from '../src/shared/api';
import type { AccountsState, RepoStatus, RepoSummary } from '../src/shared/types';
import { AppLoader } from '../src/renderer/components/AppLoader';
import { call, onNotify, onProgress } from '../src/renderer/services/api';
import { AppStateProvider, useApp } from '../src/renderer/state/AppState';

/** ISO time this many hours before now, so "3 hours ago" stays the same text on every run. */
/** An answer the story gives when it wants to. */
export function later<T = void>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => (resolve = done));
  return { promise, resolve };
}

export const hoursAgo = (h: number) => new Date(Date.now() - h * 3_600_000).toISOString();

/** The repository stories run in. */
export const repo: RepoSummary = {
  id: 'r1',
  name: 'harbor',
  path: 'C:\\work\\harbor',
  addedAt: hoursAgo(900),
  settings: { runHooks: false, allowSystemCredentials: true, allowSavedCredentials: true },
  exists: true,
  branch: 'feature/login-form',
  remoteUrl: 'https://github.com/acme/harbor.git',
  changeCount: 3,
  hasConflicts: false,
  authStatus: 'ok',
  savedSecrets: { pat: false, githubAppKey: false, encryptionAvailable: true },
  github: { owner: 'acme', repo: 'harbor' },
  provider: null,
  identity: 'github.com/acme/harbor',
  account: { id: 'a1', login: 'octo-dev' },
  missingAccount: null,
  ownerLabel: 'acme',
  worktreeOf: null,
};

/** The same repository with "Sign in as" set, so actions on GitHub can run. */
export const signedInRepo: RepoSummary = { ...repo, settings: { ...repo.settings, signIn: { commit: 'account', others: 'account' } } };

export const status: RepoStatus = {
  branch: 'feature/login-form',
  detached: false,
  headOid: '4f2a91c07be1',
  upstream: 'origin/feature/login-form',
  ahead: 0,
  behind: 0,
  staged: [],
  unstaged: [],
  untracked: [],
  conflicted: [],
  operation: null,
  lastFetchAt: hoursAgo(1),
};

const accounts: AccountsState = {
  accounts: [{ id: 'a1', login: 'octo-dev', name: 'Octo Dev', orgs: ['acme'], addedAt: hoursAgo(900), lastVerifiedAt: hoursAgo(2), method: 'token', active: true, remembered: true }],
  signedOut: [],
  activeAccountId: 'a1',
  encryptionAvailable: true,
};

/** What `app:checkUpdate` answers when a newer version is out. */
export const newVersion: UpdateCheck = {
  current: '1.0.0',
  latest: '1.1.0',
  url: 'https://github.com/jahedul-hasan-edu/git-baba/releases/tag/v1.1.0',
  notes: '- Find and replace in opened files\n- Choose the shell of a new terminal',
  publishedAt: '2026-12-30T08:48:36Z',
  status: 'available',
};

type Answers = { [C in Channel]?: ApiMap[C]['res'] | ((req: ApiMap[C]['req']) => ApiMap[C]['res'] | Promise<ApiMap[C]['res']>) };

const always: Answers = {
  'app:info': { version: '1.0.0', platform: 'win32', gitVersion: '2.47.0', encryptionAvailable: true },
  'repo:list': [repo],
  'accounts:list': accounts,
  'session:status': { accountId: 'a1', login: 'octo-dev', active: true, expiresAt: null, scopes: ['repo'] },
  'providers:connections': [],
  'repo:autoSignIn': { changed: false, more: false },
};

/** Answers the app's calls to its Rust backend with this data. A channel without an answer fails, as a broken call would. */
export function backend(answers: Answers) {
  const all: Answers = { ...always, ...answers };
  const answer = async (channel: Channel, req?: unknown) => {
    if (!(channel in all)) throw new Error(`This story has no answer for "${channel}"`);
    const a = all[channel] as unknown;
    return typeof a === 'function' ? (a as (r: unknown) => unknown)(req) : a;
  };
  mocked(call).mockImplementation(answer as unknown as typeof call);
  mocked(onNotify).mockReturnValue(() => undefined);
  mocked(onProgress).mockReturnValue(() => undefined);
}

/** An answer that never comes, to show an action while it runs. */
export const pending = () => new Promise<never>(() => undefined);

function OpenRepo({ children }: { children: ReactNode }) {
  const { activeRepo, selectRepo } = useApp();
  useEffect(() => selectRepo(repo.id), [selectRepo]);
  return activeRepo ? children : null;
}

/** Baba in the middle of the app, as App has it, for a story that needs nothing else of the app. `inApp` and `inWindow` have it too. */
export const withLoader: Decorator = (Story) => (
  <>
    <Story />
    <AppLoader />
  </>
);

/** Renders the story inside the app's state with the sample repository open. */
export const inApp: Decorator = (Story) => (
  <AppStateProvider>
    <OpenRepo>
      <Story />
    </OpenRepo>
    <AppLoader />
  </AppStateProvider>
);

/** The same, for a whole screen: it fills the window and scrolls inside it. */
export const inWindow: Decorator = (Story) => (
  <AppStateProvider>
    <OpenRepo>
      <div className="sb-window">
        <Story />
      </div>
    </OpenRepo>
    <AppLoader />
  </AppStateProvider>
);
