import { StrictMode, useState, type ComponentProps } from 'react';
import { expect, fn, spyOn, waitFor } from 'storybook/test';
import { backend, inApp } from '../../../../.storybook/backend';
import { PRESS_FIND, PRESS_REPLACE } from '../../../../.storybook/keys';
import preview from '../../../../.storybook/preview';
import { CodeEditor } from './CodeEditor';

const content = "import { start } from './app';\n\nstart();\n";

/** Keeps the text, as the Code page does. */
function Typed(props: ComponentProps<typeof CodeEditor>) {
  const [value, setValue] = useState(props.value);
  return <CodeEditor {...props} value={value} dirty={value !== props.value} onChange={setValue} />;
}

const meta = preview.meta({
  component: CodeEditor,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { path: 'src/main.ts', value: content, onChange: fn(), onSave: fn() },
  // As the app runs it in development, where React starts every part twice.
  render: (args) => (
    <StrictMode>
      <Typed {...args} />
    </StrictMode>
  ),
  beforeEach: () => backend({ 'app:clipboardText': { text: 'const a = 1;\r\nconst b = 2;' } }),
});

const end = { line: 3, col: 8 };

export const Editing = meta.story({ args: { dirty: true }, render: (args) => <CodeEditor {...args} /> });

/** Undo goes back word by word, also over a Tab, and redo brings it all back. */
export const UndoAndRedo = meta.story({
  args: { start: { from: end, to: end, keys: [], top: 0 } },
  play: async ({ args, canvas, userEvent }) => {
    const area = await canvas.findByRole<HTMLTextAreaElement>('textbox', { name: 'Edit main.ts' });
    await userEvent.keyboard('{Tab}run now');
    const typed = `${content.trimEnd()}    run now\n`;
    await expect(area).toHaveValue(typed);
    const seen: string[] = [];
    for (let i = 0; i < 3; i++) {
      await userEvent.keyboard('{Control>}z{/Control}');
      seen.push(area.value.split('\n')[2]);
    }
    await expect(seen).toEqual(['start();    run', 'start();    ', 'start();']);
    await expect(area.selectionStart).toBe(content.length - 1);
    await userEvent.keyboard('{Control>}y{/Control}{Control>}{Shift>}z{/Shift}{/Control}{Control>}y{/Control}');
    await expect(area).toHaveValue(typed);
    await userEvent.keyboard('{Control>}s{/Control}');
    await expect(args.onSave).toHaveBeenCalledOnce();
  },
});

/** Goes on where the viewer was, with what was typed there. */
export const StartedByTyping = meta.story({
  args: { start: { from: { line: 1, col: 9 }, to: { line: 1, col: 14 }, keys: [{ k: 'insert', text: 'r' }, { k: 'insert', text: 'un' }], top: 0 } },
  play: async ({ canvas, userEvent }) => {
    const area = await canvas.findByRole<HTMLTextAreaElement>('textbox', { name: 'Edit main.ts' });
    await waitFor(() => expect(area).toHaveValue(content.replace('{ start }', '{ run }')));
    await expect(area).toHaveFocus();
    await expect(area.selectionStart).toBe(12);
    await userEvent.keyboard('{Control>}z{/Control}');
    await expect(area).toHaveValue(content);
    await expect([area.selectionStart, area.selectionEnd]).toEqual([9, 14]);
  },
});

/** A file indented with tabs gets a tab, also from the Tab key. */
export const TabIndented = meta.story({
  args: { path: 'src/main.go', value: 'func main() {\n\tstart()\n}\n', start: { from: { line: 1, col: 13 }, to: { line: 1, col: 13 }, keys: [{ k: 'insert', text: '\n' }], top: 0 } },
  play: async ({ canvas, userEvent }) => {
    const area = await canvas.findByRole<HTMLTextAreaElement>('textbox', { name: 'Edit main.go' });
    await userEvent.keyboard('{Tab}x');
    await waitFor(() => expect(area).toHaveValue('func main() {\n\tx\n\tstart()\n}\n'));
  },
});

export const RightClick = meta.story({
  args: { start: { from: { line: 3, col: 0 }, to: { line: 3, col: 5 }, keys: [], top: 0 } },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const write = spyOn(navigator.clipboard, 'writeText').mockResolvedValue();
    const area = await canvas.findByRole<HTMLTextAreaElement>('textbox', { name: 'Edit main.ts' });
    const body = canvasElement.ownerDocument.body;
    const pick = async (label: string) => {
      area.dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 200, clientY: 90 }));
      const item = await waitFor(() => {
        const found = [...body.querySelectorAll<HTMLButtonElement>('[role="menuitem"]')].find((b) => b.textContent!.startsWith(label));
        expect(found).toBeVisible();
        return found!;
      });
      return item;
    };
    await expect(await pick('Undo')).toBeDisabled();
    await userEvent.keyboard('{Escape}');
    await userEvent.click(await pick('Cut'));
    await expect(write).toHaveBeenCalledWith('start');
    await waitFor(() => expect(area.value.split('\n')[2]).toBe('();'));
    await userEvent.click(await pick('Paste'));
    await waitFor(() => expect(area.value.split('\n').slice(2)).toEqual(['const a = 1;', 'const b = 2;();', '']));
    await userEvent.click(await pick('Undo'));
    await userEvent.click(await pick('Undo'));
    await waitFor(() => expect(area).toHaveValue(content));
    await userEvent.click(await pick('Select all'));
    await expect([area.selectionStart, area.selectionEnd]).toEqual([0, content.length]);
  },
});

const ports = 'const port = 80;\nlisten(port);\nlog(`on ${port}`);\n';

/** Ctrl+H: one by one, or all at once as a single undo step. */
export const FindAndReplace = meta.story({
  args: { value: ports },
  play: async ({ canvas, userEvent }) => {
    const area = await canvas.findByRole<HTMLTextAreaElement>('textbox', { name: 'Edit main.ts' });
    // What is selected is what to look for.
    area.setSelectionRange(6, 10);
    await userEvent.keyboard(PRESS_REPLACE);
    const into = await canvas.findByRole('textbox', { name: 'Replace with' });
    await expect(into).toHaveFocus();
    const count = canvas.getByRole('status');
    await expect(canvas.getByRole('searchbox', { name: 'Find' })).toHaveValue('port');
    await waitFor(() => expect(count).toHaveTextContent('1/3'));
    await userEvent.keyboard('$&port{Enter}');
    // The replacement holds the search itself, and it goes on behind it.
    const once = ports.replace('port', () => '$&port');
    await waitFor(() => expect(area).toHaveValue(once));
    await waitFor(() => expect(count).toHaveTextContent('2/3'));
    await userEvent.keyboard('{Control>}{Enter}{/Control}');
    await waitFor(() => expect(count).toHaveTextContent('3 replaced'));
    const all = once.replaceAll('port', () => '$&port');
    await expect(area).toHaveValue(all);
    // Undo works from the bar right after a replacement.
    await userEvent.keyboard('{Control>}z{/Control}');
    await waitFor(() => expect(area).toHaveValue(once));
    await waitFor(() => expect(count).toHaveTextContent('2/3'));
    await userEvent.keyboard('{Control>}z{/Control}');
    await waitFor(() => expect(area).toHaveValue(ports));
    await expect(into).toHaveValue('$&port');
    await userEvent.keyboard('{Control>}y{/Control}');
    await waitFor(() => expect(area).toHaveValue(once));
  },
});

/** Typing in the text goes on where the cursor is; the marks follow, and never move it. */
export const TypeWhileFinding = meta.story({
  args: { value: ports },
  play: async ({ canvas, userEvent }) => {
    const area = await canvas.findByRole<HTMLTextAreaElement>('textbox', { name: 'Edit main.ts' });
    await userEvent.keyboard(PRESS_FIND);
    await canvas.findByRole('searchbox', { name: 'Find' });
    await userEvent.keyboard('port');
    const count = canvas.getByRole('status');
    await waitFor(() => expect(count).toHaveTextContent('1/3'));
    await userEvent.click(area);
    area.setSelectionRange(0, 0);
    await userEvent.keyboard('// port, port');
    await waitFor(() => expect(area).toHaveValue(`// port, port${ports}`));
    await waitFor(() => expect(count).toHaveTextContent('5 found'));
    await expect([area.selectionStart, area.selectionEnd]).toEqual([13, 13]);
    // On from the cursor.
    await userEvent.keyboard('{F3}');
    await waitFor(() => expect(count).toHaveTextContent('3/5'));
    await expect(area).toHaveFocus();
    await expect(area.value.slice(area.selectionStart, area.selectionEnd)).toBe('port');
    await userEvent.keyboard('{Escape}');
    await waitFor(() => expect(canvas.queryByRole('searchbox')).toBeNull());
    await expect(area).toHaveFocus();
  },
});

/** Goes on from the viewer's find bar, with the replacement made there. */
export const StartedByReplacing = meta.story({
  args: { value: ports, start: { from: { line: 2, col: 7 }, to: { line: 2, col: 11 }, keys: [], top: 0, find: { run: 'one', state: { query: 'port', into: 'address', caps: false, word: false, replace: true } } } },
  play: async ({ canvas, userEvent }) => {
    const area = await canvas.findByRole<HTMLTextAreaElement>('textbox', { name: 'Edit main.ts' });
    await waitFor(() => expect(area).toHaveValue(ports.replace('listen(port)', 'listen(address)')));
    await waitFor(() => expect(canvas.getByRole('status')).toHaveTextContent('2/2'));
    await expect(canvas.getByRole('textbox', { name: 'Replace with' })).toHaveFocus();
    await userEvent.keyboard('{Control>}z{/Control}');
    await waitFor(() => expect(area).toHaveValue(ports));
  },
});
