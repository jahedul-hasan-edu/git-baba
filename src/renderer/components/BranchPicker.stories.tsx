import { useState } from 'react';
import { expect, fn, waitFor, within } from 'storybook/test';
import { hoursAgo } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { BranchPicker } from './BranchPicker';

const meta = preview.meta({
  component: BranchPicker,
  tags: ['ai-generated'],
  parameters: { docs: { story: { inline: false, height: '420px' } } },
  args: {
    value: 'feature/login-form',
    title: 'Branch',
    onChange: fn(),
    items: [
      { name: 'feature/login-form', current: true, ahead: 2, subject: 'Validate the email field', date: hoursAgo(2) },
      { name: 'main', behind: 1, subject: 'Release 2.3', date: hoursAgo(30) },
      { name: 'fix/tray-icon', subject: 'Redraw the tray icon', date: hoursAgo(75) },
      { name: 'origin/develop', remote: true, subject: 'Merge the login form', date: hoursAgo(9) },
    ],
  },
  render: function Render(args) {
    const [value, setValue] = useState(args.value);
    return (
      <BranchPicker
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

export const Closed = meta.story();

export const Searching = meta.story({
  play: async ({ args, canvas, canvasElement, userEvent }) => {
    await userEvent.click(canvas.getByRole('button', { name: /login-form/ }));
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.type(await page.findByPlaceholderText('Search branches…'), 'tray');
    await userEvent.keyboard('{Enter}');
    await expect(args.onChange).toHaveBeenCalledWith('fix/tray-icon');
  },
});

export const NoMatch = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(canvas.getByRole('button', { name: /login-form/ }));
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.type(await page.findByPlaceholderText('Search branches…'), 'zzz');
    await waitFor(() => expect(page.getByText('No branch matches “zzz”')).toBeVisible());
  },
});

export const Disabled = meta.story({ args: { disabled: true } });
