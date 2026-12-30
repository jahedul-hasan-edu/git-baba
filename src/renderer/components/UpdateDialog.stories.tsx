import { expect, fn, mocked, waitFor, within } from 'storybook/test';
import { backend, inApp, newVersion } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { call } from '../services/api';
import { UpdateDialog } from './UpdateDialog';

const meta = preview.meta({
  component: UpdateDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '480px' } } },
  args: { onClose: fn() },
});

/** Opened from the status bar, with the answer it already has. The release page opens in the browser. */
export const Available = meta.story({
  args: { found: newVersion },
  beforeEach: () => backend({ 'shell:openExternal': undefined }),
  play: async ({ canvasElement, userEvent }) => {
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Check for updates' }));
    await expect(dialog.getByText('Version 1.1.0 is available')).toBeVisible();
    await userEvent.click(dialog.getByRole('button', { name: 'Get v1.1.0' }));
    await expect(mocked(call)).toHaveBeenLastCalledWith('shell:openExternal', { url: newVersion.url });
    await expect(mocked(call)).not.toHaveBeenCalledWith('app:checkUpdate');
  },
});

/** Opened from the Help menu: it asks GitHub itself. Here the computer is offline. */
export const Offline = meta.story({
  beforeEach: () => backend({ 'app:checkUpdate': { ...newVersion, latest: null, url: null, notes: null, publishedAt: null, status: 'unknown', message: 'Could not reach GitHub. Check your connection and try again.' } }),
  play: async ({ canvasElement }) => {
    const page = within(canvasElement.ownerDocument.body);
    await waitFor(() => expect(page.getByText('Could not tell')).toBeVisible());
    await expect(page.queryByRole('button', { name: /^Get/ })).toBeNull();
  },
});
