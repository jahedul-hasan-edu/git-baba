import { expect, fn, within } from 'storybook/test';
import { commits } from '../../../../.storybook/git';
import preview from '../../../../.storybook/preview';
import { CommitMenu } from './CommitMenu';

const meta = preview.meta({
  component: CommitMenu,
  tags: ['ai-generated'],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '620px' } } },
  args: { x: 24, y: 24, commit: commits[1], current: 'feature/login-form', headHash: commits[0].hash, onAction: fn(), onClose: fn() },
});

export const Default = meta.story({
  play: async ({ args, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByText('Revert this commit…'));
    await expect(args.onAction).toHaveBeenCalledWith('revert', undefined);
  },
});

/** The four ways to reset, with the one that loses work last and in red. */
export const Submenu = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.hover(await page.findByText('Reset feature/login-form to this'));
    const hard = (await page.findByText('Hard — discard everything (undoable)')).closest('[role=menuitem]')!;
    const row = page.getByRole('menuitem', { expanded: true });
    // Beside its row, not over it.
    await expect(hard.getBoundingClientRect().left).toBeGreaterThan(row.getBoundingClientRect().right);
    await expect(getComputedStyle(hard).color).not.toBe(getComputedStyle(row).color);
  },
});

/** What makes no sense on the current commit is dimmed, and the arrow keys show where you are. */
export const CurrentCommit = meta.story({
  args: { commit: commits[0] },
  play: async ({ canvasElement, userEvent }) => {
    const rows = await within(canvasElement.ownerDocument.body).findAllByRole('menuitem');
    const lit = () => rows.filter((row) => getComputedStyle(row).backgroundColor !== 'rgba(0, 0, 0, 0)').length;
    await expect(rows[0]).toHaveAttribute('aria-disabled', 'true');
    await expect(getComputedStyle(rows[0]).opacity).toBe('0.5');
    await expect(lit()).toBe(0);
    await userEvent.keyboard('{ArrowDown}');
    await expect(lit()).toBe(1);
  },
});
