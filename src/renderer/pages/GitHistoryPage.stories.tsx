import { useEffect } from 'react';
import type { Decorator } from '@storybook/react-vite';
import { expect, waitFor, within } from 'storybook/test';
import { backend, inWindow, pending, repo, status } from '../../../.storybook/backend';
import { commit, commits } from '../../../.storybook/git';
import preview from '../../../.storybook/preview';
import { useApp } from '../state/AppState';
import { GitHistoryPage } from './GitHistoryPage';

const answers = {
  'graph:refs': { current: 'feature/login-form', branches: ['feature/login-form', 'main'], remotes: ['origin/feature/login-form', 'origin/main'], tags: ['v2.3.0'] },
  'graph:authors': [{ name: 'Octo Dev', email: 'octo@example.com', commits: 2 }, { name: 'Sam Lee', email: 'sam@example.com', commits: 1 }],
  'git:status': status,
  'graph:tips': '4f2a91c',
  'graph:log': { commits, hasMore: false, mainRef: 'main' },
  'graph:decorate': {},
  'graph:commit': commit,
};

const meta = preview.meta({
  component: GitHistoryPage,
  tags: ['ai-generated'],
  decorators: [inWindow],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '620px' } } },
  beforeEach: () => backend(answers),
});

/** The list view; the graph is what opens first. */
export const Linear = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('radio', { name: 'Linear' }));
    await userEvent.click((await canvas.findAllByText('Validate the email field'))[0]);
    await waitFor(() => expect(canvas.getAllByText('LoginForm.tsx')[0]).toBeVisible());
  },
});

export const Graph = meta.story();

/** The picked commit stays marked, in both views and after one of its files was opened. */
export const PickedCommit = meta.story({
  beforeEach: () => {
    // Every commit was made on one branch, so pointing at one tints the others.
    const made = commits.map((c) => ({ ...c, branch: 'feature/login-form' }));
    backend({ ...answers, 'graph:tips': 'one branch', 'graph:log': { commits: made, hasMore: false, mainRef: 'main' } });
  },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const row = (hash: string) => canvasElement.querySelector<HTMLElement>(`[data-hash="${hash}"]`)!;
    await userEvent.click(await canvas.findByRole('radio', { name: 'Linear' }));
    await waitFor(() => expect(canvasElement.querySelector('.run-head')).toHaveTextContent('3 commits'));
    await userEvent.click(row(commits[0].hash));
    await expect(row(commits[0].hash)).toHaveAttribute('aria-current', 'true');
    await userEvent.hover(row(commits[1].hash));
    await waitFor(() => expect(row(commits[1].hash)).toHaveClass('lane-hl'));
    const [picked, other] = [commits[0], commits[1]].map((c) => row(c.hash));
    await waitFor(() => expect(getComputedStyle(picked).backgroundColor).not.toBe(getComputedStyle(other).backgroundColor));

    await userEvent.click((await canvas.findAllByText('LoginForm.tsx'))[0]);
    const dialog = await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: /Validate the email field/ });
    await userEvent.click(within(dialog).getByRole('button', { name: 'Close' }));
    await expect(row(commits[0].hash)).toHaveAttribute('aria-current', 'true');

    await userEvent.click(canvas.getByRole('radio', { name: 'Graph' }));
    await waitFor(() => expect(canvasElement.querySelector(`g[data-hash="${commits[0].hash}"] .bx-sel-ring`)).toBeVisible());
  },
});

/** The title opens the rest of the commit: its description, branch, tags, parents and release. */
export const CommitDetails = meta.story({
  beforeEach: () => backend({ ...answers, 'graph:commit': { ...commit, body: 'Addresses without a domain were accepted.', refs: [...commit.refs, 'tag: v2.4.0'] } }),
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByRole('radio', { name: 'Linear' }));
    await userEvent.click((await canvas.findAllByText('Validate the email field'))[0]);
    await userEvent.click(await canvas.findByRole('button', { name: 'Validate the email field' }));
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: /Validate the email field/ }));
    await waitFor(() => expect(dialog.getByText('Addresses without a domain were accepted.')).toBeVisible());
    await expect(dialog.getByText('v2.4.0')).toBeVisible();
    await expect(dialog.getByTitle('Go to parent')).toHaveTextContent('7de01b2');
  },
});

export const NoCommits = meta.story({ beforeEach: () => backend({ ...answers, 'graph:log': { commits: [], hasMore: false, mainRef: null } }) });

const unread = { ...repo, id: 'unread' };

/** Opens a repository no other story opens: the page shows a list it already read at once, without loading. */
const inUnreadRepo: Decorator = (Story) => {
  const { activeRepo, selectRepo } = useApp();
  useEffect(() => selectRepo(unread.id), [selectRepo]);
  return activeRepo?.id === unread.id ? <Story /> : <></>;
};

export const Loading = meta.story({
  decorators: [inUnreadRepo],
  beforeEach: () => backend({ ...answers, 'repo:list': [repo, unread], 'graph:log': pending }),
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByRole('status')).toHaveTextContent('Reading history'));
  },
});
