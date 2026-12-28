import { expect, fn, spyOn, waitFor } from 'storybook/test';
import { backend, inApp } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { FileView } from './FileView';

const remove = fn().mockName('remove');

const meta = preview.meta({
  component: FileView,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { file: { path: 'src/main.ts', hash: '4f2a91c07be1', content: "import { start } from './app';\n\nstart();\n", binary: false, truncated: false }, line: null, term: '', onLink: fn(), toolbar: null, menu: [{ icon: '🗑', label: 'Delete file…', danger: true, run: remove }] },
});

export const Default = meta.story({
  play: async ({ canvas, userEvent }) => {
    remove.mockClear();
    await userEvent.click(await canvas.findByRole('button', { name: 'More actions' }));
    await userEvent.click(await canvas.findByRole('menuitem', { name: 'Delete file…' }));
    await expect(remove).toHaveBeenCalledOnce();
    await expect(canvas.queryByRole('menu')).toBeNull();
  },
});

export const MarkdownFile = meta.story({ args: { file: { path: 'README.md', hash: '4f2a91c07be1', content: '# Harbor\n\nA desktop client for Git.\n', binary: false, truncated: false } } });

export const BinaryFile = meta.story({ args: { file: { path: 'dist/harbor.bin', hash: '4f2a91c07be1', content: '', binary: true, truncated: false } } });

const tabbed = { path: 'src/main.go', hash: '4f2a91c07be1', content: 'func main() {\n\tstart()\n\n\tstop()\n}\n', binary: false, truncated: false };

/** Puts the text cursor before `text`, as a click there does. */
async function cursorAt(root: HTMLElement, line: number, col: number) {
  const code = root.querySelector<HTMLElement>('.code-lines')!;
  const row = code.querySelector(`[data-ln="${line}"]`)!;
  row.dispatchEvent(new MouseEvent('click', { bubbles: true }));
  await waitFor(() => expect(row).toHaveClass('active'));
  code.focus();
  const walk = document.createTreeWalker(row.querySelector('.lc')!, NodeFilter.SHOW_TEXT);
  let left = col;
  for (let n = walk.nextNode(); n; n = walk.nextNode()) {
    if (left <= n.textContent!.length) return window.getSelection()!.collapse(n, left);
    left -= n.textContent!.length;
  }
}

/** Typing starts the editor at the cursor, and the page's own keys stay quiet. */
export const TypingStartsEditing = meta.story({
  args: { file: tabbed, onEdit: fn() },
  play: async ({ args, canvas, canvasElement, userEvent }) => {
    await canvas.findByText('stop');
    // The tab is drawn as four spaces: the seventh drawn character is the third of the line's text.
    await cursorAt(canvasElement, 2, 6);
    const page = fn();
    window.addEventListener('keydown', page);
    await userEvent.keyboard('t');
    window.removeEventListener('keydown', page);
    await expect(page).not.toHaveBeenCalled();
    const here = { line: 2, col: 3 };
    await expect(args.onEdit).toHaveBeenCalledWith({ from: here, to: here, keys: [{ k: 'insert', text: 't' }], top: 0 });
  },
});

export const PastingStartsEditing = meta.story({
  args: { file: tabbed, onEdit: fn() },
  beforeEach: () => backend({ 'app:clipboardText': { text: 'one\r\ntwo' } }),
  play: async ({ args, canvas, canvasElement, userEvent }) => {
    await canvas.findByText('stop');
    await cursorAt(canvasElement, 5, 1);
    await userEvent.keyboard('{Control>}v{/Control}');
    await waitFor(() => expect(args.onEdit).toHaveBeenCalledWith(expect.objectContaining({ from: { line: 5, col: 1 }, keys: [{ k: 'insert', text: 'one\ntwo' }] })));
  },
});

/** Only the file's text is selected and copied, with its own tabs. A file that can't be changed offers no more than that. */
export const CopyFromReadOnly = meta.story({
  args: { file: tabbed },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const write = spyOn(navigator.clipboard, 'writeText').mockResolvedValue();
    const row = (await canvas.findByText('stop')).closest('tr')!;
    canvasElement.querySelector<HTMLElement>('.code-lines')!.focus();
    await userEvent.keyboard('{Control>}a{/Control}');
    row.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 200, clientY: 120 }));
    const body = canvasElement.ownerDocument.body;
    await waitFor(() => expect(body.querySelectorAll('[role="menuitem"]')).toHaveLength(2));
    await userEvent.click(body.querySelector<HTMLElement>('[role="menuitem"]')!);
    await expect(write.mock.calls[0][0].replace(/\r/g, '')).toBe(tabbed.content.trimEnd());
    await expect(body.querySelector('[role="menu"]')).toBeNull();
  },
});
