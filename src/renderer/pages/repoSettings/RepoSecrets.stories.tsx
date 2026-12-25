import { expect, waitFor } from 'storybook/test';
import { backend, hoursAgo, inApp, repo } from '../../../../.storybook/backend';
import { ghContext } from '../../../../.storybook/github';
import preview from '../../../../.storybook/preview';
import { RepoSecrets } from './RepoSecrets';

const secret = { name: 'DEPLOY_TOKEN', createdAt: hoursAgo(400), updatedAt: hoursAgo(90) };
const secrets = { repo: [secret], repoError: null, environments: [{ name: 'production', protected: true, secrets: [], error: null }], org: null, copilot: { exists: false, secrets: null, error: null } };

const meta = preview.meta({
  component: RepoSecrets,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { docs: { story: { inline: false, height: '460px' } } },
  args: { repoId: repo.id, ctx: ghContext },
  beforeEach: () => backend({ 'gh:adminSecrets': secrets, 'gh:adminSecretUsage': { DEPLOY_TOKEN: ['release.yml'] } }),
});

export const Default = meta.story({
  play: async ({ canvas, userEvent }) => {
    await canvas.findByText('DEPLOY_TOKEN');
    await userEvent.click(canvas.getByRole('tab', { name: /production/ }));
    await waitFor(() => expect(canvas.getByText('Nothing here yet')).toBeVisible());
  },
});

export const NoMatch = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.type(await canvas.findByRole('searchbox', { name: 'Find a secret or variable' }), 'zzz');
    await waitFor(() => expect(canvas.getByText('No secret matches “zzz”.')).toBeVisible());
  },
});

export const AllEnvironments = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('radio', { name: 'Every secret across every environment' }));
    await waitFor(() => expect(canvas.getByRole('table')).toBeVisible());
  },
});
