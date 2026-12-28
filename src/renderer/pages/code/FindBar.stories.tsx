import { useState, type ComponentProps } from 'react';
import { expect, fn } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { FindBar } from './FindBar';

/** Keeps what is typed and picked, as an opened file does. */
function Kept(props: ComponentProps<typeof FindBar>) {
  const [state, setState] = useState(props.state);
  return (
    <FindBar
      {...props}
      state={state}
      onChange={(part) => {
        setState((s) => ({ ...s, ...part }));
        props.onChange(part);
      }}
    />
  );
}

const state = { query: 'port', caps: false, word: false, into: '', replace: false };

const meta = preview.meta({
  component: FindBar,
  tags: ['ai-generated'],
  args: { state, count: 12, at: 2, onChange: fn(), onStep: fn(), onClose: fn() },
  render: (args) => <Kept {...args} />,
});

/** A file that can't be changed: nothing to replace. */
export const ReadOnly = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await expect(canvas.getByRole('status')).toHaveTextContent('3/12');
    await expect(canvas.queryByRole('button', { name: /replace/i })).toBeNull();
    await userEvent.click(canvas.getByRole('searchbox', { name: 'Find' }));
    await userEvent.keyboard('{Enter}{Shift>}{Enter}{/Shift}');
    await expect(args.onStep).toHaveBeenNthCalledWith(1, 1);
    await expect(args.onStep).toHaveBeenNthCalledWith(2, -1);
    const caps = canvas.getByRole('button', { name: 'Match case' });
    await userEvent.click(caps);
    await expect(caps).toHaveAttribute('aria-pressed', 'true');
  },
});

export const Replace = meta.story({
  args: { state: { ...state, into: 'address', replace: true }, replace: { one: fn(), all: fn() } },
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole('textbox', { name: 'Replace with' }));
    await userEvent.keyboard('{Enter}');
    await expect(args.replace!.one).toHaveBeenCalledOnce();
    await userEvent.keyboard('{Control>}{Enter}{/Control}');
    await expect(args.replace!.all).toHaveBeenCalledOnce();
    await expect(args.replace!.one).toHaveBeenCalledOnce();
  },
});

/** The arrow opens the second row. */
export const ShowReplace = meta.story({
  args: { replace: { one: fn(), all: fn() } },
  play: async ({ canvas, userEvent }) => {
    await expect(canvas.queryByRole('textbox', { name: 'Replace with' })).toBeNull();
    await userEvent.click(canvas.getByRole('button', { name: 'Show replace' }));
    await expect(canvas.getByRole('textbox', { name: 'Replace with' })).toBeVisible();
    await expect(canvas.getByRole('button', { name: 'Hide replace' })).toHaveAttribute('aria-expanded', 'true');
  },
});

export const NoResults = meta.story({
  args: { state: { ...state, replace: true }, count: 0, at: -1, replace: { one: fn(), all: fn() } },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole('status')).toHaveTextContent('No results');
    await expect(canvas.getByRole('button', { name: 'Replace all' })).toBeDisabled();
    await expect(canvas.getByRole('button', { name: /Next match/ })).toBeDisabled();
  },
});

export const Replaced = meta.story({ args: { state: { ...state, into: 'address', replace: true }, count: 0, at: -1, done: 12, replace: { one: fn(), all: fn() } } });

const roomy = async (bar: Element, field: HTMLElement) => {
  await expect(field.clientWidth).toBeGreaterThan(90);
  await expect(bar.scrollWidth).toBe(bar.clientWidth);
};

/** Beside open side panels the file is narrow: what is typed still has room. */
export const Narrow = meta.story({
  args: { state: { ...state, query: 'createServer', into: 'startServer', replace: true }, count: 246, at: 245, replace: { one: fn(), all: fn() } },
  beforeEach: ({ canvasElement }) => {
    canvasElement.style.width = '375px';
    return () => canvasElement.style.removeProperty('width');
  },
  play: ({ canvas }) => roomy(canvas.getByRole('search'), canvas.getByRole('searchbox', { name: 'Find' })),
});

/** In a small window the buttons go under their field. */
export const Narrowest = Narrow.extend({
  beforeEach: ({ canvasElement }) => {
    canvasElement.style.width = '250px';
  },
});
