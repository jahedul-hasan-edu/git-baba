import { expect, fn } from 'storybook/test';
import { inApp } from '../../../../.storybook/backend';
import { commit } from '../../../../.storybook/git';
import preview from '../../../../.storybook/preview';
import { CommitDetailHeader } from './CommitDetailHeader';

const meta = preview.meta({
  component: CommitDetailHeader,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { details: commit, branch: 'feature/login-form', index: 0, total: 3, onStep: fn(), onCopySha: fn(), onParent: fn(), canOpenParent: () => true, onTitle: fn() },
});

export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Show details' }));
    await userEvent.click(canvas.getByTitle('Copy full SHA (C)'));
    await expect(args.onCopySha).toHaveBeenCalledOnce();
  },
});

export const MergeCommit = meta.story({ args: { details: { ...commit, subject: 'Merge feature/login-form', isMerge: true, parents: ['81bd0e3c07be', '7de01b2c4a10'] }, index: 1 } });
