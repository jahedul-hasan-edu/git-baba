import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, hoursAgo, inApp, pending, repo } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { TransplantDialog } from './TransplantDialog';

const change = {
  source: 'feature/login-form', base: 'develop', target: 'main', sourceOid: '4f2a91c07be1', targetOid: '81bd0e3c07be', mergesSkipped: 0, leftBehind: 0, files: ['src/login/Form.tsx'], suggestedBranch: 'login-form-to-main', currentBranch: 'feature/login-form', dirty: 0, operation: null,
  commits: [{ hash: '4f2a91c07be1', shortHash: '4f2a91c', parents: ['7de01b2c4a10'], author: 'Octo Dev', email: 'octo@example.com', date: hoursAgo(2), subject: 'Validate the email field', refs: [], alreadyInTarget: false, files: ['src/login/Form.tsx'] }],
};

const meta = preview.meta({
  component: TransplantDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '640px' } } },
  args: { repoId: repo.id, source: 'feature/login-form', base: 'develop', target: 'main', localTargets: ['main'], onClose: fn(), onDone: fn() },
  beforeEach: () => backend({ 'git:transplantPreview': change, 'git:transplant': pending }),
});

export const Running = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const button = await within(canvasElement.ownerDocument.body).findByRole('button', { name: /^Bring/ });
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

/** Uncommitted changes have to be committed or stashed first. */
export const UncommittedChanges = meta.story({
  beforeEach: () => backend({ 'git:transplantPreview': { ...change, dirty: 2 } }),
  play: async ({ canvasElement }) => {
    await expect(await within(canvasElement.ownerDocument.body).findByRole('button', { name: /^Bring/ })).toBeDisabled();
  },
});
