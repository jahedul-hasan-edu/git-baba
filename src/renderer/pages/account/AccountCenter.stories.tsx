import { expect, waitFor } from 'storybook/test';
import { backend, inApp } from '../../../../.storybook/backend';
import { profile } from '../../../../.storybook/profile';
import preview from '../../../../.storybook/preview';
import { AccountCenter } from './AccountCenter';

const meta = preview.meta({
  component: AccountCenter,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '620px' } } },
  beforeEach: () => backend({ 'gh:acctProfile': profile }),
});

export const Default = meta.story({
  play: async ({ canvas, userEvent }) => {
    const settings = await canvas.findByRole('tab', { name: /Settings/ });
    await userEvent.click(settings);
    await expect(settings).toHaveAttribute('aria-selected', 'true');
  },
});

export const NoAccount = meta.story({
  beforeEach: () => backend({ 'accounts:list': { accounts: [], signedOut: [], activeAccountId: null, encryptionAvailable: true }, 'session:status': { accountId: null, login: null, active: false, expiresAt: null, scopes: [] } as never }),
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('tab', { name: /Overview/ }));
    await waitFor(() => expect(canvas.getByRole('button', { name: 'Sign in with browser' })).toBeVisible());
  },
});
