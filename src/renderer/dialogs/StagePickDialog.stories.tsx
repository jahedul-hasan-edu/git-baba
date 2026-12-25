import { expect, fn, within } from 'storybook/test';
import { pending } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { StagePickDialog } from './StagePickDialog';

const meta = preview.meta({
  component: StagePickDialog,
  tags: ['ai-generated'],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '460px' } } },
  args: {
    files: [
      { path: 'src/login/LoginForm.tsx', kind: 'modified', area: 'unstaged' },
      { path: 'src/login/login.css', kind: 'added', area: 'untracked' },
      { path: 'README.md', kind: 'modified', area: 'unstaged' },
    ],
    onCancel: fn(),
    onStage: fn(async () => undefined),
  },
});

/** Everything is picked at first; a click on a row leaves it out. */
export const Default = meta.story({
  play: async ({ args, canvasElement, userEvent }) => {
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'What goes in this commit?' }));
    await userEvent.click(dialog.getByRole('option', { name: /README\.md/ }));
    await userEvent.click(dialog.getByRole('button', { name: /^Stage 2/ }));
    await expect(args.onStage).toHaveBeenCalledWith(['src/login/login.css', 'src/login/LoginForm.tsx']);
  },
});

export const Staging = meta.story({
  args: { onStage: fn(pending) },
  play: async ({ canvasElement, userEvent }) => {
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'What goes in this commit?' }));
    await userEvent.click(dialog.getByRole('button', { name: /^Stage 3/ }));
    await expect(dialog.getByRole('button', { name: 'Cancel' })).toBeDisabled();
  },
});
