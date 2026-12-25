import { expect, fn, waitFor } from 'storybook/test';
import { backend, inApp, pending, repo } from '../../../../.storybook/backend';
import { prFiles } from '../../../../.storybook/prFiles';
import { pullRequest } from '../../../../.storybook/github';
import preview from '../../../../.storybook/preview';
import { PrFiles, ThreadView } from './PrFiles';

const meta = preview.meta({
  component: PrFiles,
  subcomponents: { ThreadView },
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '620px' } } },
  args: { repoId: repo.id, pr: pullRequest, onFilesLoaded: fn() },
  beforeEach: () => backend({ 'gh:prFiles': { files: prFiles, truncated: false, headOid: pullRequest.headRefOid } }),
});

export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.type(await canvas.findByRole('searchbox', { name: 'Filter changed files…' }), 'css');
    await waitFor(() => expect(canvas.getAllByText(/login\.css/)[0]).toBeVisible());
    await expect(args.onFilesLoaded).toHaveBeenCalled();
  },
});

export const Loading = meta.story({ beforeEach: () => backend({ 'gh:prFiles': pending }) });
