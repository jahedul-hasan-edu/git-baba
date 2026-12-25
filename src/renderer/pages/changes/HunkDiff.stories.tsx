import { expect, fn } from 'storybook/test';
import { inApp } from '../../../../.storybook/backend';
import { diffs } from '../../../../.storybook/git';
import preview from '../../../../.storybook/preview';
import { HunkDiff } from './HunkDiff';

const meta = preview.meta({
  component: HunkDiff,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { file: { path: 'src/login/LoginForm.tsx', kind: 'modified', area: 'unstaged' }, diff: diffs[0], busy: false, onApply: fn(), onWhole: fn(), onClose: fn() },
});

export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByTitle('View and file actions'));
    await expect(await canvas.findByRole('menuitemradio', { name: /Unified/ })).toBeChecked();
    await userEvent.click(canvas.getByRole('menuitem', { name: 'Stage file' }));
    await expect(args.onWhole).toHaveBeenCalledWith('stage');
  },
});

export const PickingLines = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByTitle('View and file actions'));
    await userEvent.click(await canvas.findByRole('menuitemradio', { name: /Interactive/ }));
    await userEvent.click(canvas.getByTitle('View and file actions'));
    await expect(await canvas.findByRole('menuitemradio', { name: /Interactive/ })).toBeChecked();
  },
});

export const Staged = meta.story({ args: { file: { path: 'src/login/LoginForm.tsx', kind: 'modified', area: 'staged' } } });

export const Binary = meta.story({ args: { file: { path: 'assets/logo.png', kind: 'modified', area: 'unstaged' }, diff: { ...diffs[0], oldPath: 'assets/logo.png', newPath: 'assets/logo.png', binary: true, hunks: [] } } });
