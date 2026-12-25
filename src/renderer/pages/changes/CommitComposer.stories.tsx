import { useState } from 'react';
import { expect, fn } from 'storybook/test';
import { backend, inApp, pending, repo } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { CommitComposer } from './CommitComposer';

const meta = preview.meta({
  component: CommitComposer,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: {
    repoId: repo.id,
    message: 'feat: Add the login form',
    setMessage: fn(),
    staged: [{ path: 'src/login/Form.tsx', kind: 'added', add: 64, del: 0 }],
    canCommit: true,
    primaryLabel: 'Commit staged (1)',
    blockedReason: null,
    amendAllowed: false,
    amendHint: 'The last commit is already pushed',
    busy: false,
    branch: 'feature/login-form',
    onCommit: fn(),
  },
});

export const ReadyToCommit = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Commit staged (1)' }));
    await expect(args.onCommit).toHaveBeenCalledWith('commit');
    await userEvent.click(canvas.getByRole('button', { name: 'More commit options' }));
    await userEvent.click(canvas.getByRole('menuitem', { name: /Commit & push/ }));
    await expect(args.onCommit).toHaveBeenCalledWith('commit-push');
  },
});

export const NothingToCommit = meta.story({ args: { message: '', staged: [], canCommit: false, primaryLabel: 'Commit', blockedReason: 'No changes to commit.' } });

export const Committing = meta.story({
  args: { busy: true },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole('button', { name: 'Commit staged (1)' })).toHaveAttribute('aria-busy', 'true');
    await expect(canvas.getByRole('button', { name: 'More commit options' })).toBeDisabled();
  },
});

/** Generate reads the changed files, then fills in the message. */
export const Generating = meta.story({
  render: function Render(args) {
    const [message, setMessage] = useState('');
    return <CommitComposer {...args} message={message} setMessage={setMessage} />;
  },
  beforeEach: () => backend({ 'git:diffFile': pending }),
  play: async ({ canvas, userEvent }) => {
    const button = await canvas.findByRole('button', { name: /Generate/ });
    await userEvent.click(button);
    await expect(button).toHaveAttribute('aria-busy', 'true');
    await expect(button).toHaveTextContent('Generate');
  },
});
