import { expect, fn, mocked, waitFor, within } from 'storybook/test';
import { backend, inApp, pending } from '../../../.storybook/backend';
import { expectLoader } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { keepDraft } from '../pages/code/drafts';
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

/** What the window's own menu sends. */
const choose = (id: string) =>
  mocked(onNotify).mockImplementation((listen) => {
    const timer = setTimeout(() => listen({ type: 'menu', id }));
    return () => clearTimeout(timer);
  });
/** Help, "Check for updates". */
const askForUpdates = () => choose('update');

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

const quit = fn().mockName('app:quit');
/** The app was asked to close (or restart) while these files have unsaved edits. */
const endWith = (how: 'close' | 'restart', files: string[]) => () => {
  quit.mockClear();
  backend({ 'app:quit': quit });
  files.forEach((path, i) => keepDraft(`edited-${i}`, { kind: 'edit', path, create: false, original: 'port = 80', content: 'port = 8080' }));
  choose(how);
  return () => files.forEach((_, i) => keepDraft(`edited-${i}`, null));
};

/** Closing the app asks first while a file has unsaved edits. Cancel keeps it open. */
export const ClosingWithUnsavedEdits = meta.story({
  beforeEach: endWith('close', ['src/server.ts']),
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const ask = await page.findByRole('alertdialog', { name: 'Close Git Baba' });
    await expect(ask).toHaveTextContent('src/server.ts');
    await expect(ask).toHaveTextContent('Your unsaved edits to this file are lost.');
    await userEvent.click(within(ask).getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(page.queryByRole('alertdialog')).toBeNull());
    await expect(quit).not.toHaveBeenCalled();
  },
});

export const RestartingWithUnsavedEdits = meta.story({
  beforeEach: endWith('restart', ['src/server.ts', 'docs/setup.md']),
  play: async ({ canvasElement, userEvent }) => {
    const ask = await within(canvasElement.ownerDocument.body).findByRole('alertdialog', { name: 'Restart Git Baba' });
    await expect(ask).toHaveTextContent('Your unsaved edits to these files are lost.');
    await userEvent.click(within(ask).getByRole('button', { name: 'Discard and restart' }));
    await waitFor(() => expect(quit).toHaveBeenCalledWith({ restart: true }));
  },
});

/** Saved in the meantime: it closes without a question. */
export const ClosingWithNothingUnsaved = meta.story({
  beforeEach: endWith('close', []),
  play: async ({ canvasElement }) => {
    await waitFor(() => expect(quit).toHaveBeenCalledWith({ restart: false }));
    await expect(within(canvasElement.ownerDocument.body).queryByRole('alertdialog')).toBeNull();
  },
});
