import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, pending } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { AddAccountDialog } from './AddAccountDialog';

const meta = preview.meta({
  component: AddAccountDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '480px' } } },
  args: { onClose: fn() },
  beforeEach: () => backend({ 'accounts:add': pending, 'accounts:cliStatus': { installed: false, version: null, host: 'github.com', logins: [], active: null } }),
});

export const ChooseMethod = meta.story();

export const VerifyingToken = meta.story({
  args: { initial: 'pat' },
  play: async ({ canvasElement, userEvent }) => {
    const body = within(canvasElement.ownerDocument.body);
    const button = await body.findByRole('button', { name: 'Verify & add' });
    await expect(button).toBeDisabled();
    await userEvent.type(body.getByPlaceholderText(/github_pat_/), 'ghp_' + 'x'.repeat(24));
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});
