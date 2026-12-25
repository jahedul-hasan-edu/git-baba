import { expect, fn, waitFor } from 'storybook/test';
import { backend, inApp, repo } from '../../../.storybook/backend';
import { commits, diffs } from '../../../.storybook/git';
import preview from '../../../.storybook/preview';
import { withToasts } from '../../../.storybook/toasts';
import { DirectPull } from './DirectPull';

const review = {
  reviewId: 'p1', repoName: 'harbor', branch: 'main', upstream: 'origin/main', targetOid: commits[0].hash,
  commits: commits.slice(0, 2).map((c) => ({ hash: c.hash, shortHash: c.shortHash, author: 'Sam Lee', email: 'sam@example.com', date: '2026-05-04T09:00:00Z', subject: c.subject })),
  files: diffs, report: { status: 'NO_ISSUES_DETECTED' as const, headline: '', findings: [], flaggedFiles: [], scannedFiles: 2, partial: false, disclaimer: '' },
  localChangeCount: 0, canFastForward: true, upToDate: false,
};

const meta = preview.meta({
  component: DirectPull,
  tags: ['ai-generated'],
  decorators: [withToasts, inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '240px' } } },
  args: { repoId: repo.id, onClose: fn(), onDone: fn() },
  beforeEach: () => backend({ 'pull:prepare': review, 'pull:execute': { outcome: 'fast-forward', message: '' } }),
});

/** No window: the toasts tell how it goes. */
export const Pulled = meta.story({
  play: async ({ args, canvas }) => {
    await waitFor(() => expect(canvas.getByText('Pulled 2 commits from origin/main into main')).toBeVisible());
    await expect(args.onDone).toHaveBeenCalledOnce();
  },
});

export const Conflicts = meta.story({
  beforeEach: () => backend({ 'pull:prepare': { ...review, canFastForward: false }, 'pull:execute': { outcome: 'conflicts', message: '' } }),
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByText('The pull stopped on conflicts')).toBeVisible());
  },
});
