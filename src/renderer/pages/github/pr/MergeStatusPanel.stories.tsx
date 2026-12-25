import { expect, fn } from 'storybook/test';
import { inApp, repo } from '../../../../../.storybook/backend';
import { ghContext, pullRequest } from '../../../../../.storybook/github';
import preview from '../../../../../.storybook/preview';
import { MergeBar } from './MergeStatusPanel';

const meta = preview.meta({
  component: MergeBar,
  tags: ['ai-generated'],
  decorators: [
    (Story) => (
      <div className="story-room-above">
        <Story />
      </div>
    ),
    inApp,
  ],
  args: { repoId: repo.id, pr: pullRequest, ctx: ghContext, failing: [], rerunBusy: false, onRerun: fn(), onMerge: fn(), onRefresh: fn(), onShowChecks: fn() },
});

export const ReadyToMerge = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Merge method' }));
    await userEvent.click(canvas.getByRole('menuitemradio', { name: 'Rebase and merge' }));
    await userEvent.click(canvas.getByRole('button', { name: 'Rebase and merge' }));
    await expect(args.onMerge).toHaveBeenCalledWith('rebase');
  },
});

export const ChecksFailing = meta.story({ args: { pr: { ...pullRequest, mergeStateStatus: 'BLOCKED', checksSummary: { total: 4, passed: 3, failed: 1, pending: 0 } }, failing: ['unit tests'] } });

export const Rerunning = meta.story({
  args: { ...ChecksFailing.composed.args, rerunBusy: true },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole('button', { name: 'Re-run' })).toHaveAttribute('aria-busy', 'true');
  },
});

export const Draft = meta.story({
  args: { pr: { ...pullRequest, isDraft: true } },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole('button', { name: 'Squash and merge' })).toBeDisabled();
    await expect(canvas.getByRole('button', { name: 'Ready for review' })).toBeEnabled();
  },
});

export const Merged = meta.story({ args: { pr: { ...pullRequest, state: 'MERGED', merged: true, mergedBy: 'octo-dev', mergedAt: pullRequest.updatedAt, mergeCommitOid: '81bd0e3c07be' } } });

export const ChecksRunning = meta.story({
  args: { pr: { ...pullRequest, mergeStateStatus: 'UNKNOWN', checksSummary: { total: 4, passed: 2, failed: 0, pending: 2 } } },
  play: async ({ canvas }) => {
    await expect(await canvas.findByText('Checks running')).toBeVisible();
  },
});
