import { expect, fn, within } from 'storybook/test';
import { backend, inApp, signedInRepo } from '../../../.storybook/backend';
import { ghContext } from '../../../.storybook/github';
import preview from '../../../.storybook/preview';
import { RepoSettingsPage } from './RepoSettingsPage';

const remote = { protocol: 'https' as const, isGitHub: true, hasEmbeddedCredentials: false };
const remotes = [
  { ...remote, name: 'origin', fetchUrl: 'https://github.com/acme/harbor.git', pushUrl: 'https://github.com/acme/harbor.git' },
  { ...remote, name: 'fork', fetchUrl: 'https://github.com/octo-dev/harbor.git', pushUrl: 'https://github.com/octo-dev/harbor.git' },
];

const meta = preview.meta({
  component: RepoSettingsPage,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '520px' } } },
  args: { ctx: ghContext, onManageAccess: fn() },
  beforeEach: () => backend({ 'repo:list': [signedInRepo], 'git:remotes': remotes }),
});

export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click((await canvas.findAllByRole('button', { name: 'Manage' }))[0]);
    await expect(args.onManageAccess).toHaveBeenCalledOnce();
  },
});

/** origin stays; other remotes can go. */
export const RemovingRemote = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByTitle('Remove fork'));
    await expect(canvas.queryByTitle('Remove origin')).toBeNull();
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('alertdialog', { name: 'Remove remote' }));
    await expect(dialog.getByRole('button', { name: 'Remove remote' })).toBeEnabled();
  },
});

/** A password inside the address: the warning stays whole beside a long one. */
export const CredentialsInAddress = meta.story({
  globals: { viewport: { value: 'mobile2' } },
  beforeEach: () => backend({ 'repo:list': [signedInRepo], 'git:remotes': [{ ...remotes[0], hasEmbeddedCredentials: true, pushUrl: 'https://[REDACTED]@github.com/acme/harbor-with-a-long-name.git' }] }),
  play: async ({ canvas, canvasElement }) => {
    const badge = await canvas.findByText('credentials in URL!');
    await expect(badge.getBoundingClientRect().right).toBeLessThan(canvasElement.querySelector('.gs-box')!.getBoundingClientRect().right);
  },
});

/** Not linked to an account, no remote. */
export const LocalOnly = meta.story({
  args: { ctx: null },
  beforeEach: () => backend({ 'repo:list': [{ ...signedInRepo, account: null, identity: null, github: null, remoteUrl: null, settings: { runHooks: false, allowSystemCredentials: true, allowSavedCredentials: true } }], 'git:remotes': [] }),
});
