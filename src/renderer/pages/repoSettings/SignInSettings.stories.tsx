import { expect } from 'storybook/test';
import { backend, inApp, pending, signedInRepo } from '../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../.storybook/busy';
import preview from '../../../../.storybook/preview';
import { SignInSettings } from './SignInSettings';

const meta = preview.meta({
  component: SignInSettings,
  tags: ['ai-generated'],
  decorators: [inApp],
  beforeEach: () => backend({ 'repo:updateSettings': pending, 'ssh:listKeys': { directory: 'C:\\Users\\octo\\.ssh', keys: [] } }),
});

export const NotSet = meta.story({
  play: async ({ canvas, userEvent }) => {
    const button = await canvas.findByRole('button', { name: 'Set' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

export const Saved = meta.story({
  beforeEach: () => backend({ 'repo:list': [signedInRepo], 'ssh:listKeys': { directory: 'C:\\Users\\octo\\.ssh', keys: [] } }),
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole('button', { name: 'Save' })).toBeDisabled();
  },
});
