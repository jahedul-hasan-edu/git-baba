import { expect, fn } from 'storybook/test';
import { backend, hoursAgo } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { AccountCredentialFields } from './AccountCredentialFields';

const meta = preview.meta({
  component: AccountCredentialFields,
  tags: ['ai-generated'],
  args: {
    account: { id: 'a1', login: 'octo-dev', name: 'Octo Dev', orgs: ['acme'], addedAt: hoursAgo(900), lastVerifiedAt: hoursAgo(2), method: 'token', active: false, remembered: false },
    encryptionAvailable: true,
    purpose: 'sign in to octo-dev',
    onChange: fn(),
  },
  beforeEach: () => backend({ 'accounts:cliStatus': { installed: true, version: '2.62.0', host: 'github.com', logins: ['octo-dev'], active: 'octo-dev' } }),
});

export const Default = meta.story({
  play: async ({ canvas, userEvent }) => {
    const choices = await canvas.findAllByRole('radio');
    await userEvent.click(choices[choices.length - 1]);
    await expect(choices[choices.length - 1]).toBeChecked();
  },
});

export const WithoutGitHubCli = meta.story({ beforeEach: () => backend({ 'accounts:cliStatus': { installed: false, version: null, host: 'github.com', logins: [], active: null } }) });
