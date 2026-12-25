import { expect, fn, waitFor } from 'storybook/test';
import { hoursAgo, inApp, repo } from '../../../../../.storybook/backend';
import { ghContext, pullRequest } from '../../../../../.storybook/github';
import preview from '../../../../../.storybook/preview';
import { DiffStat, PrHero } from './PrHero';

const meta = preview.meta({
  component: PrHero,
  subcomponents: { DiffStat },
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { repoId: repo.id, pr: pullRequest, ctx: ghContext, onRefresh: fn(), onBack: fn() },
});

export const Open = meta.story({
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByText('Open')).toBeVisible());
  },
});

export const Draft = meta.story({ args: { pr: { ...pullRequest, isDraft: true } } });

export const Merged = meta.story({ args: { pr: { ...pullRequest, state: 'MERGED', mergedAt: hoursAgo(1) } as never } });
