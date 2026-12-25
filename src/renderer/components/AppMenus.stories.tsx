import { expect, waitFor, within } from 'storybook/test';
import { inApp } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { AppMenus } from './AppMenus';

const meta = preview.meta({
  component: AppMenus,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '620px' } } },
  render: () => (
    <>
      <AppMenus />
      <p>Press ? for the shortcuts.</p>
    </>
  ),
});

/** Nothing shows until the window's own menu or a shortcut asks for a dialog. */
export const ShortcutsByKeyboard = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await canvas.findByText('Press ? for the shortcuts.');
    await expect(page.queryByRole('dialog')).toBeNull();
    await userEvent.keyboard('?');
    await waitFor(() => expect(page.getByRole('dialog', { name: 'Keyboard shortcuts' })).toBeVisible());
  },
});
