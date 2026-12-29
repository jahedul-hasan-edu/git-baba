import { expect, fn, spyOn, waitFor } from 'storybook/test';
import { backend, inApp } from '../../../../.storybook/backend';
import { PRESS_FIND, PRESS_REPLACE } from '../../../../.storybook/keys';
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
    await waitFor(() => expect(body.querySelectorAll('[role="menuitem"]')).toHaveLength(3));
    await userEvent.click(body.querySelector<HTMLElement>('[role="menuitem"]')!);
    await expect(write.mock.calls[0][0].replace(/\r/g, '')).toBe(tabbed.content.trimEnd());
    await expect(body.querySelector('[role="menu"]')).toBeNull();
  },
});

/** What is marked in the text: every other match, and the current one. */
const marked = () => ['find', 'find-now'].map((name) => [...(CSS.highlights.get(name) ?? [])].map(String));

const server = { path: 'src/server.go', hash: '4f2a91c07be1', content: 'port := 80\n\tPort(port)\n\n\t// the report\n', binary: false, truncated: false };

/** Ctrl+F finds in the opened file, also when something else on the page has the keyboard. */
export const Find = meta.story({
  args: { file: server },
  play: async ({ canvas, canvasElement, userEvent }) => {
    await canvas.findByText('// the report');
    await userEvent.keyboard(PRESS_FIND);
    await expect(await canvas.findByRole('searchbox', { name: 'Find' })).toHaveFocus();
    await userEvent.keyboard('port');
    const count = canvas.getByRole('status');
    await waitFor(() => expect(count).toHaveTextContent('1/4'));
    // The tab before "Port" is drawn as four spaces.
    await expect(marked()).toEqual([['Port', 'port', 'port'], ['port']]);
    await userEvent.keyboard('{Enter}');
    await waitFor(() => expect(marked()).toEqual([['port', 'port', 'port'], ['Port']]));
    await expect(canvasElement.querySelector('tr.active')).toHaveAttribute('data-ln', '2');
    await userEvent.click(canvas.getByRole('button', { name: 'Whole word' }));
    await waitFor(() => expect(count).toHaveTextContent('2/3'));
    await userEvent.click(canvas.getByRole('button', { name: 'Match case' }));
    await waitFor(() => expect(count).toHaveTextContent('2/2'));
    await userEvent.keyboard('{F3}');
    await waitFor(() => expect(count).toHaveTextContent('1/2'));
    // It can't be changed, so there is nothing to replace.
    await userEvent.keyboard(PRESS_REPLACE);
    await expect(canvas.queryByRole('textbox', { name: 'Replace with' })).toBeNull();
    // Closed: the match is selected in the file.
    await userEvent.click(canvas.getByRole('button', { name: /^Close/ }));
    await waitFor(() => expect(canvas.queryByRole('searchbox')).toBeNull());
    await expect(marked()).toEqual([[], []]);
    await expect(String(window.getSelection())).toBe('port');
    await expect(canvasElement.querySelector('.code-lines')).toHaveFocus();
  },
});

/** In a preview, Ctrl+F shows the file's own text. */
export const FindInMarkdown = meta.story({
  args: { file: { path: 'README.md', hash: '4f2a91c07be1', content: '# Harbor\n\nA **desktop** client for Git.\n', binary: false, truncated: false } },
  play: async ({ canvas, userEvent }) => {
    await canvas.findByRole('heading', { name: 'Harbor' });
    await userEvent.keyboard(PRESS_FIND);
    await canvas.findByRole('searchbox', { name: 'Find' });
    await userEvent.keyboard('**');
    await waitFor(() => expect(canvas.getByRole('status')).toHaveTextContent('1/2'));
  },
});

/** The first replacement starts the editor, at the match that is current here. */
export const ReplacingStartsEditing = meta.story({
  args: { file: server, onEdit: fn() },
  play: async ({ args, canvas, userEvent }) => {
    await canvas.findByText('// the report');
    await userEvent.keyboard(PRESS_REPLACE);
    await canvas.findByRole('searchbox', { name: 'Find' });
    await userEvent.keyboard('port{Enter}{Tab}');
    await userEvent.type(canvas.getByRole('textbox', { name: 'Replace with' }), 'address');
    await expect(args.onEdit).not.toHaveBeenCalled();
    await userEvent.keyboard('{Enter}');
    await expect(args.onEdit).toHaveBeenCalledWith({
      from: { line: 2, col: 1 },
      to: { line: 2, col: 5 },
      keys: [],
      top: 0,
      find: { run: 'one', state: { query: 'port', into: 'address', caps: false, word: false, replace: true } },
    });
  },
});
