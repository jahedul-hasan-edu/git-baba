import { expect, fn, screen } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { EditMenu } from './EditMenu';

const paste = fn().mockName('paste');

const meta = preview.meta({
  component: EditMenu,
  tags: ['ai-generated'],
  parameters: { docs: { story: { inline: false, height: '340px' } } },
  args: { at: { x: 24, y: 24 }, actions: { undo: fn(), cut: fn(), copy: fn(), paste, selectAll: fn(), find: fn(), replace: fn() }, onClose: fn() },
});

/** Nothing was undone yet, so there is nothing to redo. */
export const Editing = meta.story({
  play: async ({ args, userEvent }) => {
    paste.mockClear();
    await expect(await screen.findByRole('menuitem', { name: /Redo/ })).toBeDisabled();
    await userEvent.click(screen.getByRole('menuitem', { name: /Paste/ }));
    await expect(paste).toHaveBeenCalledOnce();
    await expect(args.onClose).toHaveBeenCalled();
  },
});

export const ReadOnly = meta.story({
  args: { readOnly: true, actions: { selectAll: fn(), find: fn() } },
  play: async () => {
    await expect(await screen.findByRole('menuitem', { name: /Copy/ })).toBeDisabled();
    await expect(screen.queryByRole('menuitem', { name: /Paste/ })).toBeNull();
    await expect(screen.getByRole('menuitem', { name: /Find/ })).toBeEnabled();
    await expect(screen.queryByRole('menuitem', { name: /Replace/ })).toBeNull();
  },
});
