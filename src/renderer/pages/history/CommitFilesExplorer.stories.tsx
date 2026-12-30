import { expect, waitFor, within } from 'storybook/test';
import { backend, inApp, repo } from '../../../../.storybook/backend';
import { commit, diffs, files } from '../../../../.storybook/git';
import { PRESS_FIND } from '../../../../.storybook/keys';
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

/** The file whose changes show, such as "login.css". */
const shownFile = (root: HTMLElement) => root.querySelector('.fx-diff-head strong')?.textContent;

/** In a dialog of its own: files on the left, the picked one on the right. Only the folders of the picked file are unfolded. */
export const Split = meta.story({
  args: { split: true, start: 'src/login/LoginForm.tsx' },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const folder = (name: RegExp) => canvas.findByRole('treeitem', { name });
    await expect(await folder(/^src\/login/)).toHaveAttribute('aria-expanded', 'true');
    await expect(await folder(/^assets/)).toHaveAttribute('aria-expanded', 'false');
    await expect(canvas.queryByText('logo.png')).toBeNull();
    await userEvent.click(await canvas.findByText('login.css'));
    await waitFor(() => expect(canvasElement.querySelector('.fx-diff')).toHaveTextContent('.login { display: grid; }'));
    await userEvent.click(await folder(/^assets/));
    await expect(await canvas.findByText('logo.png')).toBeVisible();
  },
});

/** Previous and Next are beside the ⋮, not in its menu. They reach files in folded folders too. */
export const PreviousAndNext = meta.story({
  args: { split: true, start: 'src/login/LoginForm.tsx' },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const shows = (name: string, place: string) =>
      waitFor(async () => {
        await expect(shownFile(canvasElement)).toBe(name);
        await expect(canvasElement.querySelector('.fx-diff-head')).toHaveTextContent(place);
      });
    const next = await canvas.findByRole('button', { name: /^Next file/ });
    const previous = canvas.getByRole('button', { name: /^Previous file/ });
    await shows('LoginForm.tsx', '3/3');
    await userEvent.click(next);
    await shows('logo.png', '1/3');
    await expect(canvas.getByRole('treeitem', { name: /logo\.png/ })).toHaveAttribute('aria-selected', 'true');
    await userEvent.click(previous);
    await shows('LoginForm.tsx', '3/3');
    const more = canvas.getByTitle('View and file actions');
    await expect(previous.compareDocumentPosition(next) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    await expect(next.compareDocumentPosition(more) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
    await userEvent.click(more);
    const menu = within(await canvas.findByRole('menu'));
    await waitFor(() => expect(menu.getByRole('menuitem', { name: /^Copy path/ })).toBeVisible());
    await expect(menu.queryByRole('menuitem', { name: /Previous|Next/ })).toBeNull();
  },
});

/** ↑ and ↓ go from file to file and unfold what is in the way. ← and → fold and unfold, Home and End go to the ends. */
export const ArrowKeys = meta.story({
  args: { split: true, start: 'src/login/login.css' },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const shows = (name: string) => waitFor(() => expect(shownFile(canvasElement)).toBe(name));
    const tree = await canvas.findByRole('tree', { name: 'Changed files' });
    const active = () => canvasElement.ownerDocument.getElementById(tree.getAttribute('aria-activedescendant')!);
    const folder = (name: RegExp) => canvas.getByRole('treeitem', { name });
    await expect(tree).toHaveFocus();
    await expect(active()).toHaveTextContent('login.css');

    await userEvent.keyboard('{ArrowDown}');
    await shows('LoginForm.tsx');
    await userEvent.keyboard('{ArrowUp}{ArrowUp}');
    await shows('logo.png');
    await expect(folder(/^assets/)).toHaveAttribute('aria-expanded', 'true');

    // To the folder, fold it, and unfold it. The file stays on the right.
    await userEvent.keyboard('{ArrowLeft}');
    await expect(active()).toBe(folder(/^assets/));
    await userEvent.keyboard('{ArrowLeft}');
    await expect(folder(/^assets/)).toHaveAttribute('aria-expanded', 'false');
    await shows('logo.png');
    await userEvent.keyboard('{ArrowRight}');
    await expect(folder(/^assets/)).toHaveAttribute('aria-expanded', 'true');
    await userEvent.keyboard('{Enter}');
    await expect(folder(/^assets/)).toHaveAttribute('aria-expanded', 'false');
    await userEvent.keyboard('{ArrowUp}');
    await shows('LoginForm.tsx');

    await userEvent.keyboard('{Home}');
    await shows('logo.png');
    await userEvent.keyboard('{End}');
    await shows('LoginForm.tsx');
    await expect(tree).toHaveFocus();
  },
});

/** The rest of the dialog by keyboard: search, layout, view, the list, the menu and the whole file. */
export const Keys = meta.story({
  args: { split: true, start: 'src/login/LoginForm.tsx' },
  beforeEach: () => backend({ 'graph:fileAt': { path: 'src/login/LoginForm.tsx', hash: commit.hash, content: 'export function LoginForm() {}', binary: false, truncated: false } }),
  play: async ({ canvas, canvasElement, userEvent }) => {
    const body = within(canvasElement.ownerDocument.body);
    const shows = (name: string) => waitFor(() => expect(shownFile(canvasElement)).toBe(name));
    const tree = await canvas.findByRole('tree', { name: 'Changed files' });

    // Search: every match shows, and the arrows go through them while typing.
    await userEvent.keyboard(PRESS_FIND);
    const search = canvas.getByRole('searchbox');
    await expect(search).toHaveFocus();
    await userEvent.keyboard('log');
    await expect(search).toHaveValue('log');
    await expect(canvas.getByText('logo.png')).toBeVisible();
    await userEvent.keyboard('{ArrowDown}');
    await shows('logo.png');
    await expect(search).toHaveFocus();
    await userEvent.keyboard('{Escape}');
    await expect(search).toHaveValue('');

    tree.focus();
    await userEvent.keyboard('{End}');
    await shows('LoginForm.tsx');

    const halves = () => canvasElement.querySelectorAll('.diff td.half').length;
    const sideBySide = halves() > 0;
    await userEvent.keyboard('s');
    await waitFor(() => expect(halves() > 0).toBe(!sideBySide));
    await userEvent.keyboard('s');
    await waitFor(() => expect(halves() > 0).toBe(sideBySide));

    await userEvent.keyboard('t');
    await expect(canvas.getByRole('radio', { name: 'Path' })).toBeChecked();
    await userEvent.keyboard('t');
    await expect(canvas.getByRole('radio', { name: 'Tree' })).toBeChecked();

    // Hidden from the list itself: the keyboard goes to its button, and back.
    await userEvent.keyboard('f');
    await waitFor(() => expect(canvas.getByRole('button', { name: /^Show files/ })).toHaveFocus());
    await userEvent.keyboard('f');
    await waitFor(() => expect(canvas.getByRole('tree')).toBeVisible());
    canvas.getByRole('tree').focus();

    // The menu has its own arrow keys, and gives the keyboard back.
    await userEvent.keyboard('{Shift>}{F10}{/Shift}');
    await waitFor(() => expect(canvas.getByRole('menu')).toBeVisible());
    await userEvent.keyboard('{ArrowDown}');
    await shows('LoginForm.tsx');
    await userEvent.keyboard('{Escape}');
    await waitFor(() => expect(canvas.getByRole('tree')).toHaveFocus());

    await userEvent.keyboard('o');
    const file = await body.findByRole('dialog', { name: /LoginForm\.tsx @/ });
    await waitFor(() => expect(within(file).getByRole('region')).toHaveFocus());
    await userEvent.keyboard('{ArrowDown}{Escape}');
    await waitFor(() => expect(file).not.toBeInTheDocument());
    await expect(shownFile(canvasElement)).toBe('LoginForm.tsx');
    await expect(canvas.getByRole('tree')).toHaveFocus();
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

/** The files are hidden, so the diff has the whole width. The keys still step through them. */
export const FilesHidden = meta.story({
  args: { split: true, start: 'src/login/login.css' },
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: /^Hide files/ }));
    await expect(canvasElement.querySelector('.fx-list')).toBeNull();
    await expect(canvas.queryByRole('separator')).toBeNull();
    const diff = canvasElement.querySelector('.fx-diff')!;
    const name = diff.querySelector('strong')!.textContent;
    await userEvent.keyboard(']');
    await waitFor(() => expect(diff.querySelector('strong')).not.toHaveTextContent(name!));
    await expect(canvas.getByRole('button', { name: /^Show files/ })).toHaveFocus();
    await userEvent.keyboard('{ArrowUp}');
    await waitFor(() => expect(diff.querySelector('strong')).toHaveTextContent(name!));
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

/** In the side panel: totals above, and every folder with changes on one level, with subfolders before the folder they are in. */
export const Compact = meta.story({
  args: {
    compact: true,
    dialog: true,
    files: ['README.md', 'src/App.tsx', 'src/login/api/index.ts', 'src/login/ui/Form.tsx', 'src/account/api/index.ts'].map((path, i) => ({ path, status: i === 3 ? 'added' : 'modified', additions: 10 + i, deletions: i, binary: false })),
  },
  render: (args) => (
    <div className="sb-panel">
      <CommitFilesExplorer {...args} />
    </div>
  ),
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('radio', { name: 'Tree' }));
    await expect(canvas.getByText('5 files')).toBeVisible();
    await expect(canvas.getByText('+60')).toBeVisible();
    await expect(canvas.getByText('−10')).toBeVisible();
    const folders = () => canvas.getAllByRole('treeitem').filter((el) => el.hasAttribute('aria-expanded'));
    // Two folders named "api" are told apart by the folder they are in.
    await expect(folders().map((el) => el.textContent!.replace('›', ''))).toEqual(['account/api', 'login/api', 'ui', 'src']);
    await expect(folders()[0]).toHaveAttribute('title', 'src/account/api · 1 file');

    // Folding one leaves the others as they are, also when a file in one of them is opened.
    await userEvent.click(folders()[3]);
    await expect(canvas.queryByText('App.tsx')).toBeNull();
    await expect(folders()[3]).not.toHaveClass('at');
    await expect(canvas.getByText('Form.tsx')).toBeVisible();
    await expect(canvas.getByText('README.md')).toBeVisible();
    await userEvent.click(folders()[3]);
    await expect(canvas.getByText('App.tsx')).toBeVisible();
  },
});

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
    // The list has the keyboard: ↓ goes to the next file.
    await userEvent.keyboard('{ArrowDown}');
    await waitFor(() => expect(dialog.querySelector('.fx-diff')).toHaveTextContent('const valid'));
    await userEvent.keyboard('{Escape}');
    await waitFor(() => expect(dialog).not.toBeInTheDocument());
    await expect(row).toHaveClass('on');
    await expect(canvas.getByText('logo.png')).toBeVisible();
    const list = canvasElement.querySelector('.fx-list')!;
    await expect(list.scrollHeight).toBeLessThanOrEqual(list.clientHeight);
  },
});
