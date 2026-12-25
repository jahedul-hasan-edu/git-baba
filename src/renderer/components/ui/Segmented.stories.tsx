import { useState } from 'react';
import { expect, fn } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { Segmented } from './Segmented';
import { Icon } from './Icon';

const meta = preview.meta({
  component: Segmented,
  tags: ['ai-generated'],
  args: {
    label: 'Show',
    value: 'all',
    options: [
      { value: 'all', label: 'All' },
      { value: 'open', label: 'Open' },
      { value: 'closed', label: 'Closed' },
    ],
    onChange: fn(),
  },
  render: function Render(args) {
    const [value, setValue] = useState(args.value);
    return (
      <Segmented
        {...args}
        value={value}
        onChange={(next) => {
          setValue(next);
          args.onChange(next);
        }}
      />
    );
  },
});

export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole('radio', { name: 'Open' }));
    await expect(canvas.getByRole('radio', { name: 'Open' })).toBeChecked();
    await expect(args.onChange).toHaveBeenLastCalledWith('open');
  },
});

/** One Tab stop; the arrow keys choose, and go round at the ends. */
export const ByKeyboard = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.tab();
    await expect(canvas.getByRole('radio', { name: 'All' })).toHaveFocus();
    await userEvent.keyboard('{ArrowLeft}');
    await expect(canvas.getByRole('radio', { name: 'Closed' })).toBeChecked();
    await userEvent.keyboard('{ArrowRight}');
    await expect(canvas.getByRole('radio', { name: 'All' })).toHaveFocus();
  },
});

export const Small = meta.story({ args: { size: 'sm' } });

export const Block = meta.story({ args: { block: true } });

export const IconsOnly = meta.story({
  args: {
    label: 'View',
    value: 'list',
    options: [
      { value: 'list', label: <Icon name="list" size={14} />, name: 'List' },
      { value: 'grid', label: <Icon name="grid" size={14} />, name: 'Grid' },
    ],
  },
});

export const NothingChosen = meta.story({ args: { value: null } });

export const OneNotAvailable = meta.story({
  args: {
    options: [
      { value: 'all', label: 'All' },
      { value: 'open', label: 'Open' },
      { value: 'closed', label: 'Closed', disabled: true, title: 'Nothing is closed yet' },
    ],
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole('radio', { name: 'Closed' })).toBeDisabled();
  },
});

export const Disabled = meta.story({ args: { disabled: true } });
