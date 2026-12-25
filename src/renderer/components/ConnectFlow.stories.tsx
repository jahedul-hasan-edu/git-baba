import { expect, fn } from 'storybook/test';
import { backend, hoursAgo, inApp } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { ConnectFlow } from './ConnectFlow';

const meta = preview.meta({
  component: ConnectFlow,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { provider: 'gitlab', onDone: fn(), onCancel: fn() },
  beforeEach: () => backend({ 'providers:connect': { id: 'c1', provider: 'gitlab', host: 'gitlab.com', org: null, username: 'octo.dev', displayName: 'Octo Dev', gitUsername: 'oauth2', addedAt: hoursAgo(0), lastVerifiedAt: hoursAgo(0), remembered: true } as never }),
});

export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Close' }));
    await expect(args.onCancel).toHaveBeenCalledOnce();
  },
});

export const Bitbucket = meta.story({ args: { provider: 'bitbucket' } });
