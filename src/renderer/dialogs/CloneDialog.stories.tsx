import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, hoursAgo, inApp, pending } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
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
