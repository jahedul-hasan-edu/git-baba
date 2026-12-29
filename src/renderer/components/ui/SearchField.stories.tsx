import { useState } from 'react';
import { expect, fn, waitFor } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { SearchField } from './SearchField';

const meta = preview.meta({
  component: SearchField,
  tags: ['ai-generated'],
  args: { value: '', placeholder: 'Filter changed files', onChange: fn() },
  render: function Render(args) {
    const [value, setValue] = useState(args.value);
    return (
      <SearchField
        {...args}
        value={value}
        onChange={(next) => {
          setValue(next);
          args.onChange(next);
        }}
      />
    );
  },
});

export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.type(canvas.getByRole('searchbox', { name: 'Filter changed files' }), 'login');
    await expect(args.onChange).toHaveBeenLastCalledWith('login');
    await waitFor(() => expect(canvas.getByRole('button', { name: 'Clear' })).toBeVisible());
  },
});

/** In a narrow bar, such as Find in an opened file: all the room is for the text. */
export const Bare = meta.story({
  args: { value: 'login', bare: true },
  play: async ({ canvas, userEvent }) => {
    await expect(canvas.queryByRole('button', { name: 'Clear' })).toBeNull();
    await userEvent.click(canvas.getByRole('searchbox'));
    await userEvent.keyboard('{Escape}');
    await expect(canvas.getByRole('searchbox')).toHaveValue('');
  },
});

/** × empties it and keeps the focus in the field. */
export const Clearing = meta.story({
  args: { value: 'login' },
  play: async ({ canvas, userEvent }) => {
    const field = canvas.getByRole('searchbox');
    await userEvent.click(canvas.getByRole('button', { name: 'Clear' }));
    await expect(field).toHaveValue('');
    await expect(field).toHaveFocus();
    await expect(canvas.queryByRole('button', { name: 'Clear' })).toBeNull();
  },
});

/** The first Escape only clears. The next one reaches what the field is in. */
export const EscapeClearsFirst = meta.story({
  args: { value: 'login' },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const outside = fn();
    const page = canvasElement.ownerDocument;
    page.addEventListener('keydown', outside);
    const field = canvas.getByRole('searchbox');
    await userEvent.click(field);
    await userEvent.keyboard('{Escape}');
    await expect(field).toHaveValue('');
    await expect(outside).not.toHaveBeenCalled();
    await userEvent.keyboard('{Escape}');
    await expect(outside).toHaveBeenCalledOnce();
    page.removeEventListener('keydown', outside);
  },
});

export const WithShortcut = meta.story({ args: { placeholder: 'Go to file or search code…', children: <kbd>t</kbd> } });

export const WithCount = meta.story({ args: { value: 'error', placeholder: 'Search this step', children: <span className="small muted">2/14</span> } });

export const Disabled = meta.story({ args: { disabled: true } });
