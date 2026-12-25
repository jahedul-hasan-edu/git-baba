import { expect, fn, waitFor } from 'storybook/test';
import { backend, inApp, pending } from '../../../../.storybook/backend';
import { profile } from '../../../../.storybook/profile';
import preview from '../../../../.storybook/preview';
import { ProfileOverview } from './ProfileOverview';

const meta = preview.meta({
  component: ProfileOverview,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { docs: { story: { inline: false, height: '620px' } } },
  args: { onProfile: fn() },
  beforeEach: () => backend({ 'gh:acctProfile': profile }),
});

export const Default = meta.story({
  play: async ({ args, canvas }) => {
    await waitFor(() => expect(canvas.getByText('acme/harbor')).toBeVisible());
    await expect(args.onProfile).toHaveBeenCalledWith(profile);
  },
});

export const Loading = meta.story({ beforeEach: () => backend({ 'gh:acctProfile': pending }) });
