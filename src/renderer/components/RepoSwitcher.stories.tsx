import { expect, mocked, waitFor, within } from 'storybook/test';
import { backend, inApp, repo } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { call } from '../services/api';
import { RepoSwitcher, RepoSwitcherSlot } from './RepoSwitcher';

const docs = { ...repo, id: 'r2', name: 'harbor-docs', path: 'C:\\work\\harbor-docs', branch: 'main', changeCount: 0, github: { owner: 'acme', repo: 'harbor-docs' }, identity: 'github.com/acme/harbor-docs' };
const notes = { ...repo, id: 'r3', name: 'notes', path: 'C:\\work\\notes', branch: 'main', changeCount: 0, github: null, account: null, remoteUrl: null, identity: null };

const meta = preview.meta({
  component: RepoSwitcher,
  subcomponents: { RepoSwitcherSlot },
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '520px' } } },
  render: () => (
    <>
      <RepoSwitcherSlot visibility="private" />
      <RepoSwitcher />
    </>
  ),
  beforeEach: () =>
    backend({
      'repo:list': [repo, docs, notes],
      'clone:listRepos': { login: 'octo-dev', repos: [] },
      'clone:resolveFolder': { path: 'C:\\work', exists: true, isDirectory: true, selectionId: null },
      'dialog:pickDirectory': null,
    }),
});

export const Closed = meta.story();

export const Open = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await canvas.findByTitle(/harbor — switch repository/));
    await expect(await page.findByPlaceholderText('Search repositories…')).toHaveFocus();
    await waitFor(() => expect(page.getByText('harbor-docs')).toBeVisible());
  },
});

/** Under the list: create a repository, clone one, or open one that is on this computer already. */
export const AddRepository = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const add = async (name: string) => {
      await userEvent.click(await canvas.findByTitle(/harbor — switch repository/));
      const panel = await page.findByRole('dialog', { name: 'Repositories' });
      await userEvent.click(within(panel).getByRole('button', { name }));
      await waitFor(() => expect(panel).not.toBeInTheDocument());
    };
    const opens = async (title: string) => {
      const dialog = await page.findByRole('dialog', { name: title });
      await userEvent.click(within(dialog).getByRole('button', { name: 'Close' }));
      await waitFor(() => expect(dialog).not.toBeInTheDocument());
    };
    await add('Create');
    await opens('Create repository');
    await add('Clone');
    await opens('Clone repository');
    await add('Existing');
    await waitFor(() => expect(mocked(call)).toHaveBeenCalledWith('dialog:pickDirectory', { purpose: 'open' }));

    await userEvent.click(await canvas.findByTitle(/harbor — switch repository/));
    const existing = await page.findByRole('button', { name: 'Existing' });
    await waitFor(() => expect(existing).toBeVisible());
  },
});

export const NoMatch = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await canvas.findByTitle(/harbor — switch repository/));
    await userEvent.type(await page.findByPlaceholderText('Search repositories…'), 'zzz');
    await waitFor(() => expect(page.getByText('No repository matches “zzz”.')).toBeVisible());
  },
});

/** Right-click on a repository. What it can’t do is there, but not available. */
export const ContextMenu = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await canvas.findByTitle(/harbor — switch repository/));
    await userEvent.pointer({ keys: '[MouseRight]', target: await page.findByText('notes') });
    const menu = within(await page.findByRole('menu', { name: 'Actions for notes' }));
    await expect(menu.getByRole('menuitem', { name: 'View on GitHub' })).toBeDisabled();
    await expect(menu.getByRole('menuitem', { name: 'Remove…' })).toBeEnabled();
  },
});
