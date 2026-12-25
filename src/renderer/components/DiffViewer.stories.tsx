import { expect } from 'storybook/test';
import { diffs } from '../../../.storybook/git';
import preview from '../../../.storybook/preview';
import { DiffViewer } from './DiffViewer';

const meta = preview.meta({ component: DiffViewer, tags: ['ai-generated'], args: { diff: diffs[0] } });

export const Default = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(canvas.getByTitle('View options'));
    await userEvent.click(await canvas.findByRole('menuitemradio', { name: 'Side-by-side' }));
    await expect(canvas.queryByRole('menu')).toBeNull();
  },
});

export const NothingSelected = meta.story({ args: { diff: null } });

export const Binary = meta.story({ args: { diff: { ...diffs[0], oldPath: 'assets/logo.png', newPath: 'assets/logo.png', binary: true, hunks: [] } } });

export const NoLineChanges = meta.story({ args: { diff: { ...diffs[0], hunks: [], additions: 0, deletions: 0 } } });
