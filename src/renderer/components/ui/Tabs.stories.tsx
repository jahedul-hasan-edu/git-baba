import { useState } from 'react';
import { expect, fn } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { Button } from './Button';
import { Tabs } from './Tabs';

const meta = preview.meta({
  component: Tabs,
  tags: ['ai-generated'],
  args: {
    label: 'Pull request',
    value: 'files',
    items: [
      { id: 'talk', label: 'Conversation' },
      { id: 'commits', label: 'Commits' },
      { id: 'files', label: 'Files' },
    ],
    onChange: fn(),
  },
  render: function Render(args) {
    const [value, setValue] = useState(args.value);
    return (
      <Tabs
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
    await userEvent.click(canvas.getByRole('tab', { name: 'Commits' }));
    await expect(canvas.getByRole('tab', { name: 'Commits' })).toHaveAttribute('aria-selected', 'true');
    await expect(args.onChange).toHaveBeenCalledWith('commits');
  },
});

/** One Tab stop; the arrow keys open the next tab. */
export const ByKeyboard = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.tab();
    await userEvent.keyboard('{ArrowRight}');
    await expect(canvas.getByRole('tab', { name: 'Conversation' })).toHaveFocus();
    await expect(canvas.getByRole('tab', { name: 'Conversation' })).toHaveAttribute('aria-selected', 'true');
  },
});

export const WithCounts = meta.story({
  args: {
    items: [
      { id: 'talk', label: 'Conversation', count: 4 },
      { id: 'checks', label: 'Checks', count: 12, mark: 'danger' },
      { id: 'files', label: 'Files', count: 128 },
    ],
  },
});

export const WithTools = meta.story({ args: { children: <Button size="sm">Review</Button> } });
