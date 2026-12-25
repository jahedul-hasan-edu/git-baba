import { expect, within } from 'storybook/test';
import { inApp } from '../../../../.storybook/backend';
import { ghContext } from '../../../../.storybook/github';
import preview from '../../../../.storybook/preview';
import { DangerZone } from './DangerZone';

const meta = preview.meta({
  component: DangerZone,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { docs: { story: { inline: false, height: '460px' } } },
  args: { ctx: { ...ghContext, permissions: { ...ghContext.permissions, level: 'ADMIN', canAdmin: true } } },
});

export const Closed = meta.story();

/** Each layer is a switch; the first one always goes. */
export const Choosing = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Remove…' }));
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Remove repository' }));
    const folder = dialog.getByRole('switch', { name: /Recycle Bin/ });
    await userEvent.click(folder);
    await expect(folder).toBeChecked();
    await expect(dialog.getByRole('switch', { name: /Delete acme\/harbor on GitHub/ })).not.toBeChecked();
  },
});

export const WithoutAdmin = meta.story({
  args: { ctx: ghContext },
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Remove…' }));
    await expect(await within(canvasElement.ownerDocument.body).findByRole('switch', { name: /on GitHub/ })).toBeDisabled();
  },
});
