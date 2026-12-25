import { expect } from 'storybook/test';
import { backend, inApp, pending } from '../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../.storybook/busy';
import preview from '../../../../.storybook/preview';
import { SessionGate } from './common';

const meta = preview.meta({
  component: SessionGate,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen' },
  args: { what: 'Pull requests', children: 'The page behind the sign-in' },
});

export const SignedIn = meta.story({
  play: async ({ canvas }) => {
    await expect(await canvas.findByText('The page behind the sign-in')).toBeVisible();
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
