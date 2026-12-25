import { expect, fn, waitFor } from 'storybook/test';
import { backend, hoursAgo, inApp, repo } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { AccountRepos } from './AccountRepos';

const entry = { owner: 'acme', private: true, fork: false, archived: false, description: null, updatedAt: hoursAgo(5) };
const repos = [
  { ...entry, fullName: 'acme/harbor', name: 'harbor', cloneUrl: 'https://gitlab.com/acme/harbor.git' },
  { ...entry, fullName: 'acme/harbor-docs', name: 'harbor-docs', private: false, cloneUrl: 'https://gitlab.com/acme/harbor-docs.git' },
  { ...entry, fullName: 'acme/old-site', name: 'old-site', archived: true, updatedAt: hoursAgo(9000), cloneUrl: 'https://gitlab.com/acme/old-site.git' },
];
const onGitLab = { ...repo, github: null, provider: { id: 'gitlab' as const, host: 'gitlab.com', path: 'acme/harbor', web: 'https://gitlab.com/acme/harbor' } };

const meta = preview.meta({
  component: AccountRepos,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: {
    account: { key: 'conn:c1', kind: 'connection', provider: 'gitlab', id: 'c1', login: 'octo-dev', name: 'Octo Dev', host: 'gitlab.com', org: null, repos: 1, inUse: false, status: { tone: 'ok', label: 'Connected', title: '' } },
    onClone: fn(),
    onOpen: fn(),
  },
  beforeEach: () => backend({ 'repo:list': [onGitLab], 'providers:repos': repos }),
});

/** A repository that is already in the app opens; the others can be cloned. */
export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: /^Open/ }));
    await expect(args.onOpen).toHaveBeenCalledWith('r1');
    await userEvent.type(canvas.getByRole('searchbox'), 'docs');
    await waitFor(() => expect(canvas.queryByText('old-site')).toBeNull());
    await userEvent.click(canvas.getByRole('button', { name: 'Clone' }));
    await expect(args.onClone).toHaveBeenCalledWith('https://gitlab.com/acme/harbor-docs.git');
  },
});

export const LoadFailed = meta.story({
  beforeEach: () => backend({ 'providers:repos': () => Promise.reject(new Error('timeout')) }),
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Clone by URL' }));
    await expect(args.onClone).toHaveBeenCalledWith('');
  },
});
