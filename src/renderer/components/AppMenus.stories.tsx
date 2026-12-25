import { expect, mocked, waitFor, within } from 'storybook/test';
import { backend, inApp, pending } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { onNotify } from '../services/api';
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

/** Help, "Check for updates" in the window's own menu. */
export const CheckingForUpdates = meta.story({
  beforeEach: () => {
    backend({ 'app:checkUpdate': pending });
    mocked(onNotify).mockImplementation((listen) => {
      const timer = setTimeout(() => listen({ type: 'menu', id: 'update' }));
      return () => clearTimeout(timer);
    });
  },
  play: async ({ canvasElement }) => {
    const dialog = await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Check for updates' });
    await waitFor(() => expect(within(dialog).getByRole('button', { name: 'Check again' })).toBeDisabled());
    await expect(dialog.querySelector('.ui-baba')).toBeInTheDocument();
  },
});
