import { expect, mocked, waitFor } from 'storybook/test';
import { backend, inApp, repo, status } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { call } from '../../services/api';
import { ProviderHub } from './ProviderHub';

const branch = { current: false, remote: false, oid: '81bd0e3', subject: 'Release 2.3' };

const meta = preview.meta({
  component: ProviderHub,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { repo: { ...repo, github: null, provider: { id: 'gitlab', host: 'gitlab.com', path: 'acme/harbor', web: 'https://gitlab.com/acme/harbor' } }, status, kind: 'pulls' },
  beforeEach: () => backend({ 'git:branches': [{ ...branch, name: 'main' }, { ...branch, name: 'feature/login-form', current: true }], 'shell:openExternal': undefined }),
});

/** The merge request opens on GitLab with both branches filled in. */
export const MergeRequests = meta.story({
  play: async ({ canvas, userEvent }) => {
    const open = await canvas.findByRole('button', { name: /Open new merge request on GitLab/ });
    await waitFor(() => expect(open).toBeEnabled());
    await userEvent.click(open);
    await expect(mocked(call)).toHaveBeenCalledWith('shell:openExternal', { url: expect.stringContaining('/-/merge_requests/new?') });
  },
});

export const NotPublished = meta.story({
  args: { status: { ...status, upstream: null } },
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole('button', { name: 'Publish…' })).toBeEnabled();
  },
});

export const Pipelines = meta.story({ args: { kind: 'pipelines' } });
