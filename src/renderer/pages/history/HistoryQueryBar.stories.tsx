import { useState } from 'react';
import { expect, fn, waitFor } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { HistoryQueryBar } from './HistoryQueryBar';

const meta = preview.meta({
  component: HistoryQueryBar,
  tags: ['ai-generated'],
  parameters: { docs: { story: { inline: false, height: '420px' } } },
  args: {
    scope: 'all',
    onScope: fn(),
    refs: { current: 'feature/login-form', branches: ['feature/login-form', 'main'], remotes: ['origin/main'], tags: ['v2.3.0'] },
    author: '',
    onAuthor: fn(),
    authors: [{ name: 'Octo Dev', email: 'octo@example.com', commits: 2 }, { name: 'Sam Lee', email: 'sam@example.com', commits: 1 }],
    sinceDays: null,
    onSince: fn(),
    text: '',
    onText: fn(),
    textMode: 'filter',
  },
  render: function Render(args) {
    const [text, setText] = useState(args.text);
    return (
      <HistoryQueryBar
        {...args}
        text={text}
        onText={(next) => {
          setText(next);
          args.onText(next);
        }}
      />
    );
  },
});

export const Default = meta.story();

export const PickingAnAuthor = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.type(canvas.getByRole('textbox', { name: 'Query history' }), '@sam');
    await userEvent.keyboard('{Enter}');
    await expect(args.onAuthor).toHaveBeenCalledWith('sam@example.com');
  },
});

export const NoMatch = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.type(canvas.getByRole('textbox', { name: 'Query history' }), '@zzz');
    await waitFor(() => expect(canvas.getByText('Nothing matches “zzz”.')).toBeVisible());
  },
});

export const WithFilters = meta.story({ args: { scope: 'main', author: 'octo@example.com', sinceDays: 30 } });
