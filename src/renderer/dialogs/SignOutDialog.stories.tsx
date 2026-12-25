import { fn, within } from 'storybook/test';
import { backend, inApp, pending } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { SignOutDialog } from './SignOutDialog';

const meta = preview.meta({
  component: SignOutDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '400px' } } },
  args: { onClose: fn() },
  beforeEach: () => backend({ 'accounts:signOut': pending }),
});

export const Default = meta.story();

export const SigningOut = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const button = await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Sign out of octo-dev' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});
