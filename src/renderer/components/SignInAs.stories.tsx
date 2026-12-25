import { useState } from 'react';
import { expect, fn, waitFor } from 'storybook/test';
import { backend, inApp, pending } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { SignInAs } from './SignInAs';

const meta = preview.meta({
  component: SignInAs,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { value: { commit: 'account', others: 'account' }, onChange: fn(), account: 'octo-dev', coords: { owner: 'acme', repo: 'harbor' } },
  render: function Render(args) {
    const [value, setValue] = useState(args.value);
    return <SignInAs {...args} value={value} onChange={(v) => (setValue(v), args.onChange(v))} />;
  },
  beforeEach: () => backend({ 'ssh:listKeys': { directory: 'C:\\Users\\octo\\.ssh', keys: [] }, 'github:loadKeyPath': pending }),
});

export const Account = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('radio', { name: /SSH/ }));
    await expect(args.onChange).toHaveBeenCalledWith({ commit: 'account', others: 'ssh' });
    await waitFor(() => expect(canvas.getByRole('button', { name: 'Set up SSH' })).toBeVisible());
  },
});

export const CheckingApp = meta.story({
  args: { value: { commit: 'account', others: 'app', appKeyPath: 'C:\\keys\\harbor-bot.pem', appId: '48213' } },
  play: async ({ canvas, userEvent }) => {
    const button = await canvas.findByRole('button', { name: 'Check' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});
