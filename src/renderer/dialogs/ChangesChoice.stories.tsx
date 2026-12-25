import { expect, fn } from 'storybook/test';
import preview from '../../../.storybook/preview';
import { ChangesChoice } from './ChangesChoice';

const meta = preview.meta({
  component: ChangesChoice,
  tags: ['ai-generated'],
  args: { value: 'carry', onChange: fn(), from: 'main', to: 'feature/search' },
});

export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await expect(canvas.getByRole('radio', { name: /Bring along/ })).toBeChecked();
    await userEvent.click(canvas.getByText('Stash'));
    await expect(args.onChange).toHaveBeenCalledWith('stash');
  },
});

export const Compact = meta.story({ args: { compact: true, value: 'leave' } });
