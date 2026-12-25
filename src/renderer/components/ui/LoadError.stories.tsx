import { expect, fn } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { LoadError } from './LoadError';

const meta = preview.meta({
  component: LoadError,
  tags: ['ai-generated'],
  args: { what: 'the branches and tags', error: new Error('fatal: not a git repository'), onRetry: fn() },
});

export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole('button', { name: 'Try again' }));
    await expect(args.onRetry).toHaveBeenCalledOnce();
  },
});
