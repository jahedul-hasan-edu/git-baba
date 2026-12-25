import { expect, within } from 'storybook/test';
import { backend, hoursAgo, inApp, pending } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { InstallationTokenList } from './InstallationTokenList';

const token = { id: 't1', masked: 'ghs_••••8fK2', source: 'token-page' as const, appId: '48213', repositories: ['acme/harbor'], permissions: { contents: 'write' }, createdAt: hoursAgo(0.2), expiresAt: hoursAgo(-0.8), status: 'active' as const, revokedAt: null, lastError: null, usedFor: ['push'] };

const meta = preview.meta({
  component: InstallationTokenList,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { reloadKey: 0 },
  beforeEach: () => backend({ 'github:tokenList': [token], 'github:tokenRevoke': pending }),
});

export const Revoking = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    const button = await canvas.findByRole('button', { name: 'Revoke' });
    await userEvent.click(button);
    const body = within(canvasElement.ownerDocument.body);
    await expectBusyAfter(button, async () => userEvent.click(await body.findByRole('button', { name: 'Revoke token' })));
  },
});

export const Empty = meta.story({
  beforeEach: () => backend({ 'github:tokenList': [] }),
  play: async ({ canvas }) => {
    await expect(await canvas.findByText('No installation tokens in this session yet.')).toBeVisible();
  },
});
