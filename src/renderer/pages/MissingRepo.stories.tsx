import { expect, waitFor } from 'storybook/test';
import { backend, inApp, pending, repo } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { MissingRepo } from './MissingRepo';

const meta = preview.meta({
  component: MissingRepo,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { repo: { ...repo, exists: false } },
  beforeEach: () => backend({ 'repo:remove': pending }),
});

export const Default = meta.story();

export const Removing = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Remove' }));
    await waitFor(() => expect(canvas.getByRole('button', { name: 'Locate folder…' })).toBeDisabled());
  },
});
