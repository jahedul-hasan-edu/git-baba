import { useState, type ComponentProps } from 'react';
import { expect, fn, spyOn, waitFor } from 'storybook/test';
import { backend, inApp } from '../../../../.storybook/backend';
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
  render: (args) => <Typed {...args} />,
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
