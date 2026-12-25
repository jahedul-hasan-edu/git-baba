import { expect, waitFor } from 'storybook/test';
import { backend, inApp, pending } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { AccountsPage } from './AccountsPage';

const meta = preview.meta({
  component: AccountsPage,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen' },
});

export const SignedIn = meta.story({
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByRole('button', { name: 'Sign out' })).toBeVisible());
  },
});

/** The account is remembered on this computer, so one click signs in. */
export const SigningIn = meta.story({
  beforeEach: () => backend({ 'session:status': null, 'session:signIn': pending }),
  play: async ({ canvas, userEvent }) => {
    const button = await canvas.findByRole('button', { name: 'Sign in' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});
