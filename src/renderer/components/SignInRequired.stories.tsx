import { expect, fn } from 'storybook/test';
import { inApp } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { SignInRequired } from './SignInRequired';

const meta = preview.meta({
  component: SignInRequired,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { onOpen: fn() },
});

export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Set up in Security & access' }));
    await expect(args.onOpen).toHaveBeenCalledOnce();
  },
});
