import { expect, fn } from 'storybook/test';
import { hoursAgo, inApp } from '../../../../.storybook/backend';
import { commit } from '../../../../.storybook/git';
import preview from '../../../../.storybook/preview';
import { CommitDetailHeader } from './CommitDetailHeader';

const meta = preview.meta({
  component: CommitDetailHeader,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { details: commit, index: 1, total: 7, onStep: fn(), onBack: fn(), onCopySha: fn(), onMenu: fn(), onDetails: fn() },
});

export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: /^Back to changes/ }));
    await expect(args.onBack).toHaveBeenCalledOnce();
    await userEvent.click(canvas.getByRole('button', { name: 'Newer commit (↑) · 2 of 7' }));
    await expect(args.onStep).toHaveBeenLastCalledWith(-1);
    await userEvent.click(canvas.getByRole('button', { name: 'Older commit (↓) · 2 of 7' }));
    await expect(args.onStep).toHaveBeenLastCalledWith(1);
    const actions = canvas.getByRole('button', { name: /^Commit actions/ });
    await userEvent.click(actions);
    await expect(args.onMenu).toHaveBeenLastCalledWith(actions);
    await userEvent.click(canvas.getByTitle('Copy full SHA (C)'));
    await expect(args.onCopySha).toHaveBeenCalledOnce();
    // What isn't here, such as the description, is one click on the title away.
    await userEvent.click(canvas.getByRole('button', { name: commit.subject }));
    await expect(args.onDetails).toHaveBeenCalledOnce();
  },
});

/** The number of working changes is in the tooltip of Back. The newest commit has no newer one. */
export const Newest = meta.story({
  args: { index: 0, dirty: 3 },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole('button', { name: 'Back to 3 working changes (Esc / W)' })).toBeEnabled();
    await expect(canvas.getByRole('button', { name: /^Newer commit/ })).toBeDisabled();
    await expect(canvas.getByRole('button', { name: /^Older commit/ })).toBeEnabled();
  },
});

/** In a narrow panel: the title takes two lines at most, and a long name makes room for the rest. */
export const LongTexts = meta.story({
  args: {
    details: {
      ...commit,
      subject: 'Validate the email field before the form is sent, and show what is wrong next to the field instead of in a message above the form',
      author: 'Alexandra Konstantinopoulou-Montgomery',
      date: hoursAgo(1),
    },
  },
  render: (args) => (
    <div className="sb-panel">
      <CommitDetailHeader {...args} />
    </div>
  ),
  play: async ({ canvas, canvasElement }) => {
    const sha = await canvas.findByTitle('Copy full SHA (C)');
    await expect(sha.getBoundingClientRect().right).toBeLessThanOrEqual(canvasElement.querySelector('.cdv')!.getBoundingClientRect().right);
    await expect(canvas.getByText('1h')).toBeVisible();
  },
});
