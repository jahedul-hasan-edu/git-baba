import { expect, mocked, waitFor, within } from 'storybook/test';
import { backend, inApp, pending } from '../../../.storybook/backend';
import { expectLoader } from '../../../.storybook/busy';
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
const askForUpdates = () =>
  mocked(onNotify).mockImplementation((listen) => {
    const timer = setTimeout(() => listen({ type: 'menu', id: 'update' }));
    return () => clearTimeout(timer);
  });

export const CheckingForUpdates = meta.story({
  beforeEach: () => {
    backend({ 'app:checkUpdate': pending });
    askForUpdates();
  },
  play: async ({ canvasElement }) => {
    await expectLoader(canvasElement.ownerDocument.body, 'Checking for updates');
  },
});

export const UpToDate = meta.story({
  beforeEach: () => {
    backend({ 'app:checkUpdate': { current: '1.0.0', latest: '1.0.0', url: null, notes: null, publishedAt: null, status: 'up-to-date' } });
    askForUpdates();
  },
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    await waitFor(() => expect(page.getByRole('dialog', { name: 'Check for updates' })).toBeVisible());
    await expect(page.getByText('You have the latest version')).toBeVisible();
  },
});
