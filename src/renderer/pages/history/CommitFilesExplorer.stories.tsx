import { expect, waitFor, within } from 'storybook/test';
import { inApp, repo } from '../../../../.storybook/backend';
import { commit, diffs, files } from '../../../../.storybook/git';
import preview from '../../../../.storybook/preview';
import { CommitFilesExplorer } from './CommitFilesExplorer';

const meta = preview.meta({
  component: CommitFilesExplorer,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { docs: { story: { inline: false, height: '520px' } } },
  args: { repoId: repo.id, files, diffs, atCommit: commit.hash, context: '4f2a91c · Validate the email field' },
});

export const Default = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click((await canvas.findAllByText('LoginForm.tsx'))[0]);
    await userEvent.click(await canvas.findByTitle('View and file actions'));
    await expect(await canvas.findByRole('menuitemradio', { name: 'Unified' })).toBeChecked();
  },
});

/** In a dialog of its own: files on the left, the picked one on the right. */
export const Split = meta.story({
  args: { split: true },
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByText('login.css'));
    await waitFor(() => expect(canvasElement.querySelector('.fx-diff')).toHaveTextContent('.login { display: grid; }'));
  },
});

/** The handle between the files and the diff: drag it, use the arrow keys, or double-click to reset. */
export const ResizeFiles = meta.story({
  args: { split: true },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const handle = await canvas.findByRole('separator', { name: 'Width of the file list' });
    const list = canvasElement.querySelector('.fx-list')!;
    const width = () => Math.round(list.getBoundingClientRect().width);
    const before = width();
    const x = handle.getBoundingClientRect().left + 4;
    await userEvent.pointer([
      { keys: '[MouseLeft>]', target: handle, coords: { clientX: x } },
      { target: handle, coords: { clientX: x + 80 } },
      { keys: '[/MouseLeft]', target: handle, coords: { clientX: x + 80 } },
    ]);
    await waitFor(() => expect(Math.abs(width() - before - 80)).toBeLessThanOrEqual(1));
    // Let go: moving on changes nothing.
    await userEvent.pointer({ target: handle, coords: { clientX: x + 160 } });
    await expect(Math.abs(width() - before - 80)).toBeLessThanOrEqual(1);
    handle.focus();
    await userEvent.keyboard('{ArrowLeft}');
    await waitFor(() => expect(Math.abs(width() - before - 64)).toBeLessThanOrEqual(1));
    await userEvent.dblClick(handle);
    await waitFor(() => expect(width()).toBe(before));
  },
});

/** The files are hidden, so the diff has the whole width. [ and ] still step through them. */
export const FilesHidden = meta.story({
  args: { split: true, start: 'src/login/login.css' },
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Hide files' }));
    await expect(canvasElement.querySelector('.fx-list')).toBeNull();
    await expect(canvas.queryByRole('separator')).toBeNull();
    const diff = canvasElement.querySelector('.fx-diff')!;
    const name = diff.querySelector('strong')!.textContent;
    await userEvent.keyboard(']');
    await waitFor(() => expect(diff.querySelector('strong')).not.toHaveTextContent(name!));
    await expect(canvas.getByRole('button', { name: 'Show files' })).toHaveFocus();
  },
});

/** An image has no lines to compare. */
export const NothingToShow = meta.story({
  args: { split: true, start: 'assets/logo.png' },
  play: async ({ canvas }) => {
    await canvas.findByText('No textual changes.');
  },
});

export const NoMatch = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.type(await canvas.findByRole('searchbox'), 'zzz');
    await waitFor(() => expect(canvas.getByText('No files match.')).toBeVisible());
  },
});

export const Compact = meta.story({ args: { compact: true } });

/** In the workspace a clicked file opens over the page, beside the commit's other files. */
export const InDialog = meta.story({
  args: { compact: true, dialog: true, start: undefined },
  // The list fills the height it is given, as in the side panel of the history page.
  render: (args) => (
    <div className="sb-window">
      <CommitFilesExplorer {...args} />
    </div>
  ),
  play: async ({ canvas, canvasElement, userEvent }) => {
    const row = (await canvas.findByText('login.css')).closest('.fx-file')!;
    await userEvent.click(row);
    const dialog = await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: '4f2a91c · Validate the email field' });
    await waitFor(() => expect(dialog.querySelector('.fx-diff')).toHaveTextContent('.login { display: grid; }'));
    // The list has the keyboard: ] goes to the next file.
    await userEvent.keyboard(']');
    await waitFor(() => expect(dialog.querySelector('.fx-diff')).toHaveTextContent('const valid'));
    await userEvent.keyboard('{Escape}');
    await waitFor(() => expect(dialog).not.toBeInTheDocument());
    await expect(row).toHaveClass('on');
    await expect(canvas.getByText('logo.png')).toBeVisible();
    const list = canvasElement.querySelector('.fx-list')!;
    await expect(list.scrollHeight).toBeLessThanOrEqual(list.clientHeight);
  },
});
