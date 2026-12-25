import { expect, fn } from 'storybook/test';
import { backend, hoursAgo, inApp, pending, repo } from '../../../../../.storybook/backend';
import { pullRequest } from '../../../../../.storybook/github';
import preview from '../../../../../.storybook/preview';
import type { PrCommit } from '../../../../shared/github';
import { CommitsTimeline } from './CommitsTimeline';

const first: PrCommit = { oid: '7de01b2c4a10', shortOid: '7de01b2', headline: 'Add the login form', message: 'Add the login form', author: 'Sam Lee', authorLogin: 'sam-lee', date: hoursAgo(6), additions: 48, deletions: 2, changedFiles: 3, checkState: 'SUCCESS' };

const meta = preview.meta({
  component: CommitsTimeline,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { docs: { story: { inline: false, height: '420px' } } },
  args: { repoId: repo.id, pr: pullRequest, onOpen: fn(), onChecks: fn() },
  beforeEach: () => backend({ 'gh:prCommits': { commits: [first, { ...first, oid: '4f2a91c07be1', shortOid: '4f2a91c', headline: 'Validate the email field', author: 'Octo Dev', authorLogin: 'octo-dev', date: hoursAgo(2), checkState: 'FAILURE' }], endCursor: null, hasNextPage: false, total: 2 } }),
});

export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByText('Add the login form'));
    await expect(args.onOpen).toHaveBeenCalledWith(first);
  },
});

export const Loading = meta.story({ beforeEach: () => backend({ 'gh:prCommits': pending }) });

export const ChecksRunning = meta.story({
  beforeEach: () => backend({ 'gh:prCommits': { commits: [first, { ...first, oid: '4f2a91c07be1', shortOid: '4f2a91c', headline: 'Validate the email field', checkState: 'PENDING' }], endCursor: null, hasNextPage: false, total: 2 } }),
  play: async ({ canvas }) => {
    await expect((await canvas.findByTitle(/^Checks running/)).querySelector('.ui-baba-mini')).toBeInTheDocument();
  },
});
