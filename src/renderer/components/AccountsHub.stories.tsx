import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, hoursAgo, inApp } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { AccountsHub } from './AccountsHub';

const meta = preview.meta({
  component: AccountsHub,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '620px' } } },
  args: { onClose: fn() },
  beforeEach: () => backend({ 'providers:connections': [{ id: 'c1', provider: 'gitlab', host: 'gitlab.com', org: null, username: 'octo.dev', displayName: 'Octo Dev', gitUsername: 'oauth2', addedAt: hoursAgo(200), lastVerifiedAt: hoursAgo(4), remembered: true }] }),
});

export const Default = meta.story({
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    await waitFor(() => expect(page.getByText('octo.dev')).toBeVisible());
  },
});

export const NoAccounts = meta.story({
  beforeEach: () => backend({ 'accounts:list': { accounts: [], signedOut: [], activeAccountId: null, encryptionAvailable: true } }),
  play: async ({ canvasElement }) => {
    await expect(await within(canvasElement.ownerDocument.body).findByText('No accounts yet')).toBeVisible();
  },
});
