import { expect, waitFor, within } from 'storybook/test';
import { inApp } from '../../../../../.storybook/backend';
import preview from '../../../../../.storybook/preview';
import { AccountSecurity } from './AccountSecurity';

const meta = preview.meta({
  component: AccountSecurity,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '620px' } } },
});

export const Default = meta.story();

/** GitHub only allows this on its website: every point has to be ticked, and the name typed. */
export const ChangingUsername = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click((await canvas.findAllByRole('button', { name: 'Start…' }))[0]);
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Change your username' }));
    const next = dialog.getByRole('button', { name: /Continue on github.com/ });
    for (const box of dialog.getAllByRole('checkbox')) await userEvent.click(box);
    await expect(next).toBeDisabled();
    await userEvent.type(dialog.getByRole('textbox'), 'octo-dev');
    await waitFor(() => expect(next).toBeEnabled());
  },
});
