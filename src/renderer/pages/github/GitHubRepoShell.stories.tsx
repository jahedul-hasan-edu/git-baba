import { expect, waitFor } from 'storybook/test';
import { backend, inApp, pending, repo } from '../../../../.storybook/backend';
import { ghContext } from '../../../../.storybook/github';
import preview from '../../../../.storybook/preview';
import { ConnectGitHub, GitHubRepoShell } from './GitHubRepoShell';

const meta = preview.meta({
  component: GitHubRepoShell,
  subcomponents: { ConnectGitHub },
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '520px' } } },
  args: { what: 'Pull requests', children: (ctx) => <p>{`${ctx.owner}/${ctx.name}`}</p> },
  beforeEach: () => backend({ 'gh:context': ghContext }),
});

export const Connected = meta.story({
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByText('acme/harbor')).toBeVisible());
  },
});

export const NotOnGitHub = meta.story({
  beforeEach: () => backend({ 'repo:list': [{ ...repo, github: null, remoteUrl: null, identity: null }] }),
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByText(/need a GitHub “origin” remote/)).toBeVisible());
  },
});

export const Connecting = meta.story({ beforeEach: () => backend({ 'gh:context': pending }) });
