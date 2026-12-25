import { expect, fn, waitFor } from 'storybook/test';
import { inApp } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { withToasts } from '../../../.storybook/toasts';
import { ResultCard } from './ResultCard';
import { Icon } from './ui/Icon';

const push = fn();

const meta = preview.meta({
  component: ResultCard,
  tags: ['ai-generated'],
  decorators: [withToasts, inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '200px' } } },
  args: { tone: 'ok', title: <>Merged <strong>feature/search</strong> into main</>, onClose: fn() },
});

/** Closes the dialog it came from; the next step becomes the toast's button, without its icon. */
export const WithNextStep = meta.story({
  args: { subtitle: '2 commits', actions: [{ label: <><Icon name="up" size={14} /> Push main</>, run: push, primary: true }] },
  play: async ({ args, canvas, userEvent }) => {
    const button = await canvas.findByRole('button', { name: 'Push main' });
    await waitFor(() => expect(canvas.getByText('Merged feature/search into main — 2 commits')).toBeVisible());
    await userEvent.click(button);
    await expect(push).toHaveBeenCalledOnce();
    await expect(args.onClose).toHaveBeenCalled();
  },
});

export const NeedsAttention = meta.story({
  args: { tone: 'warn', title: 'The merge stopped on 2 conflicts' },
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByRole('status')).toHaveTextContent('The merge stopped on 2 conflicts'));
  },
});
