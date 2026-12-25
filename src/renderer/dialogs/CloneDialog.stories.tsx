import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, hoursAgo, inApp, pending } from '../../../.storybook/backend';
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
    await waitFor(() => expect(body.getByRole('button', { name: 'Load repositories' })).toHaveAttribute('aria-busy', 'true'));
  },
});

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

export const Cloning = meta.story({
  beforeEach: () =>
    backend({
      'clone:listRepos': { login: 'octo-dev', repos },
      'clone:resolveFolder': { path: 'C:\\work', exists: true, isDirectory: true, selectionId: 's1' },
      'clone:start': cloning,
      'clone:authenticate': pending,
    }),
  play: async ({ canvasElement, userEvent }) => {
    const body = within(canvasElement.ownerDocument.body);
    const repository = await body.findByRole('button', { name: 'Repository' });
    await waitFor(() => expect(repository).toBeEnabled());
    await userEvent.click(repository);
    await userEvent.click(await body.findByRole('option', { name: /beacon/ }));
    await userEvent.click(body.getByRole('button', { name: 'Clone' }));
    await waitFor(() => expect(body.getByText('Receiving objects')).toBeVisible());
  },
});
