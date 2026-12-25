import { useEffect } from 'react';
import { expect, fn, waitFor, within } from 'storybook/test';
import type { GraphCommit } from '../../../shared/types';
import { backend, hoursAgo, inApp, pending, repo } from '../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../.storybook/busy';
import preview from '../../../../.storybook/preview';
import { useCommitActions, type CommitAction } from './CommitActions';

const person = { author: 'Octo Dev', email: 'octo@example.com' };
const target: GraphCommit = { hash: '7de01b2c4a10', shortHash: '7de01b2', parents: ['81bd0e3c07be'], subject: 'Add the login form', date: hoursAgo(6), refs: [], ...person };
const head: GraphCommit = { hash: '4f2a91c07be1', shortHash: '4f2a91c', parents: [target.hash], subject: 'Validate the email field', date: hoursAgo(2), refs: [], ...person };

interface Props {
  action: CommitAction;
  mode?: string;
  onChanged: () => void;
}

/** Opens the dialog of one commit action, as the commit menu in History does. */
function CommitActionDialog({ action, mode, onChanged }: Props) {
  const { run, dialog, undoBar } = useCommitActions({ repoId: repo.id, current: 'feature/login-form', branches: ['main', 'feature/login-form'], tags: ['v2.3.0'], onChanged });
  // eslint-disable-next-line react-hooks/exhaustive-deps
  useEffect(() => void run(action, target, { mode }), [action, mode]);
  return (
    <>
      {dialog}
      {undoBar}
    </>
  );
}

const meta = preview.meta({
  component: CommitActionDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '680px' } } },
  args: { action: 'checkout', onChanged: fn() },
  beforeEach: () =>
    backend({
      'history:resetPreview': { branch: 'feature/login-form', detached: false, headOid: head.hash, target: target.hash, isAncestor: true, leaving: [head], arriving: [], unpushed: [head.hash], upstream: 'origin/feature/login-form', working: { staged: 0, unstaged: 0, untracked: 0, conflicted: 0 }, operation: null },
      'history:reset': pending,
      'history:checkout': pending,
      'history:createTag': pending,
    }),
});

/** A hard reset can drop commits, so the branch name is typed first. */
export const HardReset = meta.story({
  args: { action: 'reset', mode: 'hard' },
  play: async ({ canvasElement, userEvent }) => {
    const body = within(canvasElement.ownerDocument.body);
    const button = await body.findByRole('button', { name: 'Hard reset feature/login-form → 7de01b2' });
    await expect(button).toBeDisabled();
    await userEvent.type(body.getByRole('textbox'), 'feature/login-form');
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

export const SoftReset = meta.story({ args: { action: 'reset', mode: 'soft' } });

export const Checkout = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Check Out Commit' }));
    const button = dialog.getAllByRole('button').at(-1)!;
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

export const CreateTag = meta.story({ args: { action: 'tag' } });
