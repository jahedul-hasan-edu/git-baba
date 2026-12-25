import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, pending, repo } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { RemoteChangeDialog } from './RemoteChangeDialog';

const from = { url: 'https://github.com/acme/harbor.git', protocol: 'https', host: 'github.com', owner: 'acme', repo: 'harbor' };

const meta = preview.meta({
  component: RemoteChangeDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '360px' } } },
  args: { repoId: repo.id, name: 'origin', url: 'https://github.com/acme-labs/harbor.git', onClose: fn(), onSaved: fn() },
  beforeEach: () =>
    backend({
      'git:checkRemoteChange': { name: 'origin', ok: true, unchanged: false, isNew: false, from, to: { ...from, url: 'https://github.com/acme-labs/harbor.git', owner: 'acme-labs', isGitHub: true }, checks: [{ level: 'ok', title: 'The remote answers', detail: '12 branches' }], reachable: 'yes', remoteHead: { branches: 12, defaultBranch: 'main' } },
      'git:setRemote': pending,
    }),
});

export const Saving = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const button = await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Change origin' });
    await waitFor(() => expect(button).toBeEnabled(), { timeout: 3000 });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

export const NoChange = meta.story({
  args: { url: from.url },
  beforeEach: () => backend({ 'git:checkRemoteChange': { name: 'origin', ok: true, unchanged: true, isNew: false, from, to: { ...from, isGitHub: true }, checks: [], reachable: 'skipped', remoteHead: null } }),
  play: async ({ canvasElement }) => {
    const body = within(canvasElement.ownerDocument.body);
    await expect(await body.findByText('No change', undefined, { timeout: 3000 })).toBeVisible();
    await expect(body.getByRole('button', { name: 'Change origin' })).toBeDisabled();
  },
});
