import { expect, fn } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { Toasts } from './Toast';

const meta = preview.meta({
  component: Toasts,
  tags: ['ai-generated'],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '260px' } } },
  args: { onDismiss: fn() },
});

const push = fn();

export const WithAction = meta.story({
  args: { items: [{ id: 1, kind: 'success', text: 'Committed 3 files', action: { label: 'Push', run: push } }] },
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole('button', { name: 'Push' }));
    await expect(push).toHaveBeenCalledOnce();
    await expect(args.onDismiss).toHaveBeenCalledWith(1);
  },
});

/** At most three show at once. */
export const Stacked = meta.story({
  args: {
    items: [
      { id: 1, kind: 'progress', text: 'Fetching origin' },
      { id: 2, kind: 'warning', text: 'Stash applied with conflicts' },
      { id: 3, kind: 'info', text: 'Path copied' },
    ],
  },
});
