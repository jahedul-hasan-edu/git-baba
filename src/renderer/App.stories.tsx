import { expect, waitFor, within } from 'storybook/test';
import { backend, hoursAgo, pending, repo, status } from '../../.storybook/backend';
import { commit, commits } from '../../.storybook/git';
import { ghContext } from '../../.storybook/github';
import preview from '../../.storybook/preview';
import { App } from './App';
import { openTab, pruneTabs } from './services/repoTabs';

const after = <T,>(ms: number, value: T) => new Promise<T>((done) => setTimeout(() => done(value), ms));

const docsRepo = { ...repo, id: 'r2', name: 'lighthouse', path: 'C:\\work\\lighthouse', identity: 'github.com/acme/lighthouse', github: { owner: 'acme', repo: 'lighthouse' }, remoteUrl: 'https://github.com/acme/lighthouse.git' };

const answers = {
  'repo:list': [repo, docsRepo],
  'git:status': status,
  'git:switchSession': null,
  'git:worktrees': [],
  'git:changeStats': { staged: {}, unstaged: {} },
  'graph:refs': { current: 'feature/login-form', branches: ['feature/login-form', 'main'], remotes: ['origin/main'], tags: ['v2.3.0'] },
  'graph:authors': [],
  'graph:tips': '4f2a91c',
  'graph:log': { commits, hasMore: false, mainRef: 'main' },
  'graph:decorate': {},
  'graph:commit': commit,
  'gh:context': ghContext,
  'gh:access': { login: 'octo-dev', via: 'token' as const, role: 'write' as const, visible: true, fineGrained: false, pulls: { ok: true }, actions: { ok: true }, checkedAt: hoursAgo(0) },
};

const loader = (root: HTMLElement) => root.querySelector('.app-loader');

const meta = preview.meta({
  component: App,
  tags: ['ai-generated'],
  decorators: [
    (Story) => (
      <div className="sb-window">
        <Story />
      </div>
    ),
  ],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '620px' } } },
});

const withStatus = (answer: () => Promise<typeof status>) => () => {
  backend({ ...answers, 'git:status': answer });
  openTab('r1');
  openTab('r2');
};

/** A repository that takes long: Baba over the lightly blurred app. The title bar and the tabs keep working. */
export const Opening = meta.story({
  beforeEach: withStatus(pending),
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByRole('tab', { name: /harbor/ }));
    await waitFor(() => expect(loader(canvasElement)).toHaveTextContent('Opening harbor'));
    await expect(canvasElement.querySelector('.shell')).toHaveClass('loader-busy');
  },
});

/** It says "Ready" once the repository can be shown, then leaves and the blur clears. */
export const Opened = meta.story({
  beforeEach: withStatus(() => after(700, status)),
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByRole('tab', { name: /harbor/ }));
    await waitFor(() => expect(loader(canvasElement)).toHaveTextContent('Opening harbor'));
    await waitFor(() => expect(loader(canvasElement)).toHaveTextContent('Ready'), { timeout: 4000 });
    await waitFor(() => expect(loader(canvasElement)).toBeNull(), { timeout: 4000 });
    await expect(canvasElement.querySelector('.shell')).not.toHaveClass(/loader-/);
  },
});

/** Another repository is picked while one is opening: the name changes, and it still ends. */
export const SwitchedWhileOpening = meta.story({
  beforeEach: withStatus(() => after(700, status)),
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByRole('tab', { name: /harbor/ }));
    await waitFor(() => expect(loader(canvasElement)).toHaveTextContent('Opening harbor'));
    await userEvent.click(canvas.getByRole('tab', { name: /lighthouse/ }));
    await waitFor(() => expect(loader(canvasElement)).toHaveTextContent('Opening lighthouse'));
    await waitFor(() => expect(loader(canvasElement)).toBeNull(), { timeout: 4000 });
  },
});

/** Nothing shows for a quick opening, nor for picking the repository already on screen. */
export const QuickOpening = meta.story({
  beforeEach: withStatus(() => after(20, status)),
  play: async ({ canvas, canvasElement, userEvent }) => {
    // The first opening also loads the page's code, which can take longer.
    await userEvent.click(await canvas.findByRole('tab', { name: /harbor/ }));
    await after(600, null);
    await waitFor(() => expect(canvasElement.querySelector('.shell')).not.toHaveClass(/loader-/), { timeout: 4000 });

    const seen: string[] = [];
    const watch = new MutationObserver(() => loader(canvasElement) && seen.push('loader'));
    watch.observe(canvasElement, { childList: true, subtree: true });
    const tab = canvas.getByRole('tab', { name: /lighthouse/ });
    await userEvent.click(tab);
    await after(600, null);
    await userEvent.click(tab);
    await after(400, null);
    watch.disconnect();
    await expect(seen).toEqual([]);
  },
});

/** In a small window the branch dropdown lies over the panel on the right, which used to cut it off. */
export const BranchesInSmallWindow = meta.story({
  globals: { viewport: { value: 'tablet' } },
  beforeEach: () => {
    backend({ ...answers, 'git:stashList': [{ index: 0, ref: 'stash@{0}', message: 'WIP on main: 81bd0e3 Release 2.3' }], 'git:branches': [{ name: 'feature/login-form', current: true, remote: false, oid: '4f2a91c', subject: 'Validate the email field', date: hoursAgo(2) }, { name: 'main', current: false, remote: false, oid: '81bd0e3', subject: 'Release 2.3', date: hoursAgo(30) }] });
    openTab('r1');
  },
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByRole('tab', { name: /harbor/ }));
    await userEvent.click(await canvas.findByTitle(/Switch branch$/, undefined, { timeout: 4000 }));
    const stash = await within(canvasElement.ownerDocument.body).findByRole('button', { name: /^Stash/ });
    await waitFor(() => {
      const { right, top, height } = stash.getBoundingClientRect();
      expect(stash).toContainElement(canvasElement.ownerDocument.elementFromPoint(right - 4, top + height / 2) as HTMLElement);
    });
  },
});

/** The folder is gone: the page says so, and the blur never stays. */
export const FolderMissing = meta.story({
  beforeEach: () => {
    backend({ ...answers, 'repo:list': [{ ...repo, exists: false }] });
    openTab('r1');
  },
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByRole('tab', { name: /harbor/ }));
    await canvas.findByText('Folder not found');
    await waitFor(() => expect(canvasElement.querySelector('.shell')).not.toHaveClass(/loader-/), { timeout: 4000 });
  },
});

const worktreeRepo = { ...repo, id: 'w1', name: 'search-tree', path: 'C:\\work\\search-tree', branch: 'feature/search' };
const tree = { head: '4f2a91c07be1', bare: false, locked: false, prunable: false, changes: 0, date: hoursAgo(2) };
const branch = { current: false, remote: false, oid: '81bd0e3', subject: 'Release 2.3', date: hoursAgo(30) };

/** Branch, clicked in an open worktree, goes to the main folder in Branch mode, also when that was left in Worktree mode. */
export const BranchFromWorktree = meta.story({
  beforeEach: () => {
    backend({
      ...answers,
      'repo:list': [repo, worktreeRepo],
      'git:status': (r) => ({ ...status, branch: r.repoId === 'w1' ? 'feature/search' : 'feature/login-form' }),
      'git:stashList': [],
      'git:branches': [
        { ...branch, name: 'feature/login-form' },
        { ...branch, name: 'feature/search' },
        { ...branch, name: 'main' },
      ],
      'git:worktrees': (r) => [
        { ...tree, path: repo.path, branch: 'feature/login-form', main: true, current: r.repoId === 'r1' },
        { ...tree, path: worktreeRepo.path, branch: 'feature/search', main: false, current: r.repoId === 'w1' },
      ],
      'git:worktreeOpen': repo,
    });
    openTab('r1');
    openTab('w1');
  },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const group = async (name: string) => within(await canvas.findByRole('navigation', { name: 'Repository' })).findByRole('button', { name: new RegExp(`^${name}`) });
    const shows = (name: string) => waitFor(() => expect(canvasElement.querySelector('.rn-title')).toHaveTextContent(name), { timeout: 6000 });

    await userEvent.click(await canvas.findByRole('tab', { name: /harbor/ }));
    await shows('harbor');
    await userEvent.click(await group('Worktree'));
    await userEvent.click(canvas.getByRole('tab', { name: /search-tree/ }));
    await shows('search-tree');
    await waitFor(async () => expect(await group('Worktree')).toHaveAttribute('aria-expanded', 'true'));

    await userEvent.click(await group('Branch'));
    await shows('harbor');
    await expect(await group('Branch')).toHaveAttribute('aria-expanded', 'true');
    await expect(await group('Worktree')).toHaveAttribute('aria-expanded', 'false');
    await userEvent.click(await canvas.findByTitle(/Switch branch$/));
    await waitFor(() => expect(within(document.body).queryAllByRole('option').map((row) => row.title)).toEqual(['main']));
  },
});

/** Nothing in the app yet: the + of the tab strip offers what the welcome page does. */
export const FirstRepository = meta.story({
  beforeEach: () => {
    backend({ ...answers, 'repo:list': [] });
    pruneTabs(new Set());
  },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Open repository in a new tab' }));
    const panel = await within(document.body).findByRole('dialog', { name: 'Repositories' });
    await expect(panel).toHaveTextContent('No repositories yet');
    await waitFor(() => expect(within(panel).getByRole('button', { name: 'Clone' })).toBeVisible());
  },
});

/** What was unfolded in the sidebar stays while the tab is open. Closed and opened again, it starts with only Branch, or Worktree in a worktree. */
export const SidebarPerTab = meta.story({
  beforeEach: () => {
    const linked = { ...worktreeRepo, worktreeOf: 'r1' };
    backend({
      ...answers,
      'repo:list': [repo, linked],
      'git:stashList': [],
      'git:branches': [],
      'git:worktrees': (r) => [
        { ...tree, path: repo.path, branch: 'feature/login-form', main: true, current: r.repoId === 'r1' },
        { ...tree, path: linked.path, branch: 'feature/search', main: false, current: r.repoId === 'w1' },
      ],
    });
    pruneTabs(new Set());
    openTab('r1');
    openTab('w1');
  },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const unfolded = () => [...canvasElement.querySelectorAll('.rn-group[aria-expanded="true"] .rn-label')].map((label) => label.textContent);
    const show = async (tab: RegExp, title: string) => {
      await userEvent.click(await canvas.findByRole('tab', { name: tab }));
      await waitFor(() => expect(canvasElement.querySelector('.rn-title')).toHaveTextContent(title), { timeout: 6000 });
    };
    await show(/harbor/, 'harbor');
    await expect(unfolded()).toEqual(['Branch']);
    await show(/search-tree/, 'search-tree');
    await expect(unfolded()).toEqual(['Worktree']);

    await show(/harbor/, 'harbor');
    await userEvent.click(canvas.getByRole('button', { name: /^Settings ›/ }));
    await show(/search-tree/, 'search-tree');
    await show(/harbor/, 'harbor');
    await expect(unfolded()).toEqual(['Branch', 'Settings']);

    await userEvent.click(canvas.getByRole('button', { name: 'Close harbor' }));
    await waitFor(() => expect(canvasElement.querySelector('.rn-title')).toHaveTextContent('search-tree'), { timeout: 6000 });
    openTab('r1');
    await show(/harbor/, 'harbor');
    await expect(unfolded()).toEqual(['Branch']);
  },
});

/** The status bar's shell menu lies over the page, also over the panel on the right. */
export const ShellMenuOverPage = meta.story({
  beforeEach: () => {
    backend({ ...answers, 'term:busy': {}, 'term:shells': [{ id: 'powershell', name: 'PowerShell', admin: true }, { id: 'cmd', name: 'Command Prompt', admin: true }, { id: 'git-bash', name: 'Git Bash', admin: false }] });
    openTab('r1');
  },
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByRole('tab', { name: /harbor/ }));
    await waitFor(() => expect(canvasElement.querySelector('.right.rise')).toBeVisible(), { timeout: 6000 });
    await waitFor(() => expect(loader(canvasElement)).toBeNull(), { timeout: 4000 });
    await userEvent.click(canvas.getByRole('button', { name: 'Terminal' }));
    const menu = await within(document.body).findByRole('menu', { name: 'Shell' });
    await Promise.all(menu.getAnimations().map((a) => a.finished));
    const { left, right, top, bottom } = menu.getBoundingClientRect();
    for (const x of [left + 12, right - 12]) for (const y of [top + 12, bottom - 12]) await expect(menu).toContainElement(document.elementFromPoint(x, y) as HTMLElement);
    await expect(right).toBeLessThanOrEqual(window.innerWidth);
  },
});
