import { expect, fn, waitFor } from 'storybook/test';
import { backend, inApp, pending, repo } from '../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../.storybook/busy';
import { ghContext, metadata, pullRequest } from '../../../../.storybook/github';
import preview from '../../../../.storybook/preview';
import { PrList } from './PrList';

const waiting = { ...pullRequest, reviewDecision: 'REVIEW_REQUIRED' };
const items = [waiting, { ...waiting, id: 'PR_127', number: 127, title: 'Redraw the tray icon', headRefName: 'fix/tray-icon' }];

const meta = preview.meta({
  component: PrList,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen' },
  args: { repoId: repo.id, ctx: ghContext, metadata, onOpen: fn(), onCreate: fn() },
  beforeEach: () => backend({ 'gh:prList': ({ query }) => (query.after ? pending() : { items, total: 41, endCursor: 'p2', hasNextPage: true, source: 'search', counts: { open: 41, closed: 3, merged: 210 } }) }),
});

export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'New' }));
    await expect(args.onCreate).toHaveBeenCalledOnce();
  },
});

export const LoadingMore = meta.story({
  play: async ({ canvas, userEvent }) => {
    const button = await canvas.findByRole('button', { name: 'Load more · 2 of 41' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

export const Empty = meta.story({
  beforeEach: () => backend({ 'gh:prList': { items: [], total: 0, endCursor: null, hasNextPage: false } }),
  play: async ({ canvas }) => {
    await expect(await canvas.findByText('No open pull requests')).toBeVisible();
  },
});

export const Loading = meta.story({
  beforeEach: () => backend({ 'gh:prList': pending }),
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByRole('status')).toHaveTextContent('Loading pull requests'));
  },
});
