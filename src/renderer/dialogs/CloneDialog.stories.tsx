import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, hoursAgo, inApp, pending } from '../../../.storybook/backend';
import { expectLoader } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import type { CloneState } from '../../shared/types';
import { CloneDialog } from './CloneDialog';

const repos = [{ fullName: 'acme/beacon', owner: 'acme', name: 'beacon', private: true, fork: false, archived: false, description: 'Status page', updatedAt: hoursAgo(5) }];

const meta = preview.meta({
  component: CloneDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '560px' } } },
  args: { onClose: fn(), onCloned: fn(), from: 'gh:a1' },
  beforeEach: () => backend({ 'clone:listRepos': { login: 'octo-dev', repos }, 'clone:resolveFolder': { path: 'C:\\work', exists: true, isDirectory: true, selectionId: null } }),
});

export const Default = meta.story({
  play: async ({ canvasElement }) => {
    const body = within(canvasElement.ownerDocument.body);
    await waitFor(() => expect(body.getByRole('button', { name: 'Load repositories' })).toHaveAttribute('title', 'Reload repositories'));
    await expect(body.getByRole('button', { name: 'Clone' })).toBeEnabled();
  },
});

export const LoadingRepositories = meta.story({
  beforeEach: () => backend({ 'clone:listRepos': pending, 'clone:resolveFolder': { path: 'C:\\work', exists: true, isDirectory: true, selectionId: null } }),
  play: async ({ canvasElement }) => {
    const body = within(canvasElement.ownerDocument.body);
    await waitFor(() => expect(body.getByRole('button', { name: 'Repository' })).toHaveTextContent('Loading repositories…'));
    await expect(body.getByRole('button', { name: 'Load repositories' })).toBeDisabled();
  },
});

/** An answer the story gives when it wants to. */
function later<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => (resolve = done));
  return { promise, resolve };
}

const cloning: CloneState = {
  workflowId: 'w1',
  phase: 'running',
  steps: [
    { id: 'check', label: 'Check access', status: 'done' },
    { id: 'clone', label: 'Clone', status: 'running' },
  ],
  progress: { text: 'Receiving objects', percent: 42 },
  summary: { repository: 'acme/beacon', owner: 'acme', account: 'octo-dev', destination: 'C:\\work\\beacon', authentication: 'octo-dev' },
  repo: null,
  leftoverFolder: null,
};

/** The dialog steps aside, and Baba's ring fills with the real progress. Cancelling brings it back. */
export const Cloning = meta.story({
  beforeEach: () => {
    const authenticating = later<CloneState>();
    const cancelled: CloneState = { ...cloning, phase: 'cancelled', progress: null };
    backend({
      'clone:listRepos': { login: 'octo-dev', repos },
      'clone:resolveFolder': { path: 'C:\\work', exists: true, isDirectory: true, selectionId: 's1' },
      'clone:start': cloning,
      'clone:authenticate': () => authenticating.promise,
      'clone:cancel': () => {
        authenticating.resolve(cancelled);
        return cancelled;
      },
    });
  },
  play: async ({ canvasElement, userEvent }) => {
    const body = within(canvasElement.ownerDocument.body);
    const repository = await body.findByRole('button', { name: 'Repository' });
    await waitFor(() => expect(repository).toBeEnabled());
    await userEvent.click(repository);
    await userEvent.click(await body.findByRole('option', { name: /beacon/ }));
    await userEvent.click(body.getByRole('button', { name: 'Clone' }));
    await expectLoader(canvasElement.ownerDocument.body, 'Cloning acme/beacon');
    await userEvent.click(body.getByRole('button', { name: 'Cancel clone' }));
    await waitFor(() => expect(body.getByRole('dialog', { name: 'Clone repository' })).toBeVisible(), { timeout: 3000 });
    await expect(body.getByText('Cancelled.')).toBeVisible();
  },
});
