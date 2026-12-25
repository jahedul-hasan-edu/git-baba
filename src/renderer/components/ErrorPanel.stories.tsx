import { expect, fn } from 'storybook/test';
import { backend, inApp, pending } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { ErrorPanel } from './ErrorPanel';

const meta = preview.meta({
  component: ErrorPanel,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: {
    error: { code: 'auth-failed', title: 'Sign-in Was Refused', message: 'GitHub did not accept the saved token.', reasons: ['The token expired', 'The token was revoked on github.com'], actions: ['retry', 'review-auth'], technical: 'remote: Invalid username or token.' },
    onAction: fn(),
  },
});

export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Try Again' }));
    await expect(args.onAction).toHaveBeenCalledWith('retry');
  },
});

/** The repository belongs to another account that is already added. */
export const SwitchingAccount = meta.story({
  args: { error: { code: 'wrong-account', title: 'No Access With This Account', message: 'octo-dev cannot read acme/harbor.', reasons: [], actions: ['switch-account'], switchAccount: { accountId: 'a2', login: 'octo-work' } } },
  beforeEach: () => backend({ 'accounts:setActive': pending }),
  play: async ({ canvas, userEvent }) => {
    const button = await canvas.findByRole('button', { name: 'Switch to octo-work' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});
