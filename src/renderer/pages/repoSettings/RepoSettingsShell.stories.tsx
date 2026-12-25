import { expect } from 'storybook/test';
import { backend, inWindow, signedInRepo } from '../../../../.storybook/backend';
import { ghContext } from '../../../../.storybook/github';
import preview from '../../../../.storybook/preview';
import { setSettingsSection } from '../../services/settingsNav';
import { RepoSettingsShell } from './RepoSettingsShell';

const overview = {
  remote: null, available: [],
  detected: { credentialHelper: null, sshCommand: null, sshEnv: null, sshKeyPath: null, patSaved: false, githubAppKeySaved: false },
  signing: { name: 'Octo Dev', email: 'octo@example.com', signingKey: null, gpgFormat: null, commitGpgSign: false, signedMethod: null, signedLabel: null },
};

const meta = preview.meta({
  component: RepoSettingsShell,
  tags: ['ai-generated'],
  decorators: [inWindow],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '560px' } } },
  beforeEach: () => {
    backend({ 'repo:list': [signedInRepo], 'gh:context': ghContext, 'git:remotes': [], 'repo:accessOverview': overview as never, 'ssh:listKeys': { directory: 'C:\\Users\\octo\\.ssh', keys: [] } });
    return () => setSettingsSection('general');
  },
});

export const General = meta.story({
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole('heading', { name: 'General' })).toBeInTheDocument();
    await expect(await canvas.findByRole('button', { name: 'Remove…' })).toBeEnabled();
  },
});

export const SecurityAndAccess = meta.story({
  beforeEach: () => setSettingsSection('access'),
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole('heading', { name: 'Security & access' })).toBeInTheDocument();
    await expect(await canvas.findByRole('button', { name: 'Save' })).toBeDisabled();
  },
});
