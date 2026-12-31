import { expect, fn, waitFor, within } from 'storybook/test';
import type { ChangeKind } from '../../../shared/types';
import { backend, hoursAgo, inApp, pending, repo, status } from '../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../.storybook/busy';
import { PRESS_REPLACE } from '../../../../.storybook/keys';
import preview from '../../../../.storybook/preview';
import { withToasts } from '../../../../.storybook/toasts';
import { ApiError } from '../../services/api';
import { CodePage } from './CodePage';
import { keepDraft } from './drafts';

const branch = 'feature/login-form';

const meta = preview.meta({
  component: CodePage,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen' },
  beforeEach: () => {
    backend({
      'code:info': { ref: branch, current: branch, defaultBranch: 'main', branches: [branch, 'main'], remoteBranches: [], tags: [], commitCount: 0, lastCommit: null, languages: {}, readme: null },
      'git:status': status,
      'code:tree': [],
      'code:lastCommits': {},
      'code:writeFile': pending,
    });
    keepDraft(repo.id, null);
  },
});

export const EmptyRepository = meta.story({
  play: async ({ canvas }) => {
    const text = await canvas.findByText('This repository is empty.');
    await waitFor(() => expect(text).toBeVisible());
  },
});

export const SavingFile = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: /Add a README/ }));
    const button = await canvas.findByRole('button', { name: 'Save & commit…' });
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

export const Loading = meta.story({
  beforeEach: () => backend({ 'code:info': pending, 'git:status': status }),
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByRole('status')).toHaveTextContent('Reading the repository'));
  },
});

const text = 'const port = 80;\n';
const written = fn().mockName('code:writeFile');
const file = (path: string) => ({ path, name: path, type: 'file' as const, size: text.length });

const filesAnd = (more: Parameters<typeof backend>[0]) => {
  let saved = text;
  written.mockClear();
  backend({
    'code:info': { ref: branch, current: branch, defaultBranch: 'main', branches: [branch, 'main'], remoteBranches: [], tags: [], commitCount: 1, lastCommit: { hash: '4f2a91c07be1', author: 'Octo Dev', date: hoursAgo(2), subject: 'Set the port' }, languages: {}, readme: null },
    'git:status': status,
    'code:tree': [file('config.ts'), file('server.ts')],
    'code:lastCommits': {},
    'code:file': ({ path }) => ({ path, hash: '4f2a91c07be1', content: text, binary: false, truncated: false }),
    'gh:readLocalFile': ({ path }) => ({ path, content: saved, truncated: false }),
    'code:writeFile': (req) => {
      written(req);
      saved = req.content;
      return undefined;
    },
    'graph:blame': () => {
      throw new Error('No line history in this story');
    },
    ...more,
  });
};
const withFiles = () => filesAnd({});

/** In a narrow window the files take the tree's place, with the last commit on one line. */
export const NarrowWindow = meta.story({
  globals: { viewport: { value: 'mobile1' } },
  beforeEach: withFiles,
  play: async ({ canvas, canvasElement }) => {
    await waitFor(() => expect(canvasElement.querySelector('.file-tr')).toBeVisible());
    await expect(canvas.getByPlaceholderText('Go to file or search code…')).toBeVisible();
    await expect(canvasElement.querySelector('.code-explore > .ct')).not.toBeVisible();
  },
});

/** Typing in an opened file edits it in place. Saving keeps the editor and its undo history. */
export const EditInPlace = meta.story({
  beforeEach: withFiles,
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click((await canvas.findAllByText('config.ts'))[0]);
    const code = await waitFor(() => {
      const el = canvasElement.querySelector<HTMLElement>('.code-lines');
      expect(el).toBeVisible();
      return el!;
    });
    code.focus();
    await userEvent.keyboard('//');
    const area = await canvas.findByRole<HTMLTextAreaElement>('textbox', { name: 'Edit config.ts' });
    await waitFor(() => expect(area).toHaveValue(`//${text}`));
    await userEvent.keyboard('{Control>}s{/Control}');
    await canvas.findByRole('button', { name: 'Done' });
    await expect(written).toHaveBeenCalledWith(expect.objectContaining({ path: 'config.ts', content: `//${text}`, create: false, original: text }));
    await userEvent.keyboard('{Control>}z{/Control}');
    await waitFor(() => expect(area).toHaveValue(text));
    await canvas.findByRole('button', { name: 'Cancel' });
  },
});

/** Another file, or a folder, asks before the unsaved edits go. */
export const UnsavedEdits = meta.story({
  beforeEach: withFiles,
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click((await canvas.findAllByText('config.ts'))[0]);
    await userEvent.click(await canvas.findByRole('button', { name: 'Edit' }));
    const area = await canvas.findByRole<HTMLTextAreaElement>('textbox', { name: 'Edit config.ts' });
    await userEvent.type(area, 'x');
    const other = canvasElement.querySelector<HTMLElement>('.ct [title^="server.ts"], .ct [title*="server.ts"]') ?? canvas.getAllByText('server.ts')[0];
    await userEvent.click(other);
    const body = canvasElement.ownerDocument.body;
    const ask = await waitFor(() => {
      const el = body.querySelector<HTMLElement>('[role="alertdialog"]');
      expect(el).toBeVisible();
      return el!;
    });
    await expect(ask).toHaveTextContent('Your unsaved edits to this file are lost.');
    await userEvent.click([...ask.querySelectorAll('button')].find((b) => b.textContent === 'Discard edits')!);
    await waitFor(() => expect(canvasElement.querySelector('.cv-tab')).toHaveTextContent('server.ts'));
    await expect(canvas.queryByRole('textbox', { name: /^Edit / })).toBeNull();
  },
});

/** The file got other text on disk while it was edited: saving asks first, and keeps a copy of that text. */
export const ChangedOnDisk = meta.story({
  decorators: [withToasts],
  beforeEach: () =>
    filesAnd({
      'code:writeFile': (req) => {
        written(req);
        if (!req.confirmed) throw new ApiError({ code: 'file-changed', title: 'File Changed', message: 'config.ts changed on disk after you opened it.', reasons: [], actions: [] });
        return { backupDir: 'C:\\backups\\harbor' };
      },
    }),
  play: async ({ canvas, canvasElement, userEvent }) => {
    const screen = within(canvasElement.ownerDocument.body);
    await userEvent.click((await canvas.findAllByText('config.ts'))[0]);
    await userEvent.click(await canvas.findByRole('button', { name: 'Edit' }));
    const area = await canvas.findByRole<HTMLTextAreaElement>('textbox', { name: 'Edit config.ts' });
    await userEvent.type(area, 'x');
    const typed = area.value;
    await userEvent.click(canvas.getByRole('button', { name: 'Save' }));
    const ask = within(await screen.findByRole('alertdialog', { name: 'Overwrite File' }));
    await waitFor(() => expect(ask.getByText("That change is replaced. A backup copy is saved in the app's data folder first.")).toBeVisible());
    await userEvent.click(ask.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
    await expect(area).toHaveValue(typed);
    await expect(written).toHaveBeenCalledTimes(1);
    await userEvent.click(canvas.getByRole('button', { name: 'Save' }));
    const again = within(await screen.findByRole('alertdialog', { name: 'Overwrite File' }));
    await userEvent.click(again.getByRole('button', { name: 'Overwrite' }));
    await canvas.findByText('Saved config.ts. Backup: C:\\backups\\harbor');
    await expect(written).toHaveBeenLastCalledWith(expect.objectContaining({ path: 'config.ts', content: typed, original: text, confirmed: true }));
    await canvas.findByRole('button', { name: 'Done' });
  },
});

/** Replace all in an opened file: nothing is written until it is saved. */
export const ReplaceAll = meta.story({
  beforeEach: withFiles,
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click((await canvas.findAllByText('config.ts'))[0]);
    await waitFor(() => expect(canvasElement.querySelector('.code-lines')).not.toBeNull());
    await userEvent.keyboard(PRESS_REPLACE);
    await canvas.findByRole('searchbox', { name: 'Find' });
    await userEvent.keyboard('port{Tab}');
    await userEvent.type(canvas.getByRole('textbox', { name: 'Replace with' }), 'PORT');
    await userEvent.click(canvas.getByRole('button', { name: 'Replace all' }));
    const area = await canvas.findByRole<HTMLTextAreaElement>('textbox', { name: 'Edit config.ts' });
    const changed = text.replace('port', 'PORT');
    await waitFor(() => expect(area).toHaveValue(changed));
    await waitFor(() => expect(canvas.getByRole('status')).toHaveTextContent('1 replaced'));
    await expect(written).not.toHaveBeenCalled();
    await userEvent.keyboard('{Control>}s{/Control}');
    await canvas.findByRole('button', { name: 'Done' });
    await expect(written).toHaveBeenCalledWith(expect.objectContaining({ path: 'config.ts', content: changed }));
  },
});

const change = (path: string, kind: ChangeKind) => ({ path, kind, area: kind === 'untracked' ? ('untracked' as const) : ('unstaged' as const) });

/** Changed files have an icon before the name; a folder with changes has a dot. Opened, the breadcrumb shows the same icon. */
export const ChangedFiles = meta.story({
  beforeEach: () => {
    withFiles();
    backend({
      'code:info': { ref: branch, current: branch, defaultBranch: 'main', branches: [branch, 'main'], remoteBranches: [], tags: [], commitCount: 1, lastCommit: { hash: '4f2a91c07be1', author: 'Octo Dev', date: hoursAgo(2), subject: 'Set the port' }, languages: {}, readme: null },
      'git:status': { ...status, staged: [], unstaged: [change('config.ts', 'modified'), change('src/main.ts', 'modified'), change('server.ts', 'deleted')], untracked: [change('notes.txt', 'untracked')] },
      'code:tree': ({ path }) => (path ? [{ ...file('main.ts'), path: 'src/main.ts' }] : [{ name: 'src', path: 'src', type: 'dir', size: null }, file('config.ts'), file('server.ts')]),
      'code:lastCommits': {},
      'code:file': ({ path }) => ({ path, hash: '4f2a91c07be1', content: text, binary: false, truncated: false }),
      'gh:readLocalFile': ({ path }) => ({ path, content: text, truncated: false }),
      'graph:blame': () => {
        throw new Error('No line history in this story');
      },
    });
  },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const table = await waitFor(() => {
      const el = canvasElement.querySelector<HTMLElement>('.file-table');
      expect(el).toBeVisible();
      return within(el!);
    });
    for (const name of ['Modified', 'New', 'Deleted', 'Contains changes']) await waitFor(() => expect(table.getByRole('img', { name })).toBeVisible());
    await userEvent.click(table.getByText('config.ts'));
    const crumbs = within(await canvas.findByRole('navigation', { name: 'Breadcrumb' }));
    await waitFor(() => expect(crumbs.getByRole('img', { name: 'Modified' })).toBeVisible());
    await userEvent.click(crumbs.getByRole('button', { name: repo.name }));
    await waitFor(() => expect(canvasElement.querySelector('.file-table')).toBeVisible());
  },
});

/** Saving a file that is not UTF-8 would replace its accented letters, so it isn't opened for editing. */
export const NotUtf8 = meta.story({
  decorators: [withToasts],
  beforeEach: () => filesAnd({ 'gh:readLocalFile': ({ path }) => ({ path, content: 'caf\uFFFD\n', truncated: false, notUtf8: true }) }),
  play: async ({ canvas, userEvent }) => {
    await userEvent.click((await canvas.findAllByText('config.ts'))[0]);
    await userEvent.click(await canvas.findByRole('button', { name: 'Edit' }));
    await canvas.findByText('This file is not UTF-8 text — edit it in your editor instead.');
    await expect(canvas.queryByRole('textbox', { name: /^Edit / })).toBeNull();
  },
});

const deleted = fn().mockName('code:deleteFile');
const deletion = { path: 'config.ts', kind: 'deleted' as const, area: 'staged' as const };

/** Asks, deletes, and says where the copy is. `staged`: the deletion can be committed. */
const deleting = (staged: boolean) => () => {
  deleted.mockClear();
  filesAnd({
    'code:deleteFile': (req) => {
      deleted(req);
      return { backupDir: 'C:\\backups\\harbor' };
    },
    'git:status': () => ({ ...status, staged: staged && deleted.mock.calls.length ? [deletion] : [] }),
    'commit:prepare': {
      confirmationId: 'c1', repoName: repo.name, branch, files: [deletion],
      identity: { name: 'Octo Dev', email: 'octo@example.com', signingKey: null, gpgFormat: null, commitGpgSign: false },
      signingOptions: [], defaultSigning: 'none', hooksEnabled: true, operation: null, savedSshKey: null, accountAuthor: null,
    },
  });
};

/** Git can't bring back a file that was never committed, so a copy is kept. There is nothing to commit. */
export const DeleteNewFile = meta.story({
  decorators: [withToasts],
  beforeEach: deleting(false),
  play: async ({ canvas, canvasElement, userEvent }) => {
    const screen = within(canvasElement.ownerDocument.body);
    await userEvent.click((await canvas.findAllByText('config.ts'))[0]);
    await userEvent.click(await canvas.findByRole('button', { name: 'More actions' }));
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Delete file' }));
    const ask = within(await screen.findByRole('alertdialog', { name: 'Delete File' }));
    await waitFor(() => expect(ask.getByText("A backup copy is saved in the app's data folder first.")).toBeVisible());
    await expect(deleted).not.toHaveBeenCalled();
    await userEvent.click(ask.getByRole('button', { name: 'Delete file' }));
    await canvas.findByText('Deleted config.ts. Backup: C:\\backups\\harbor');
    await expect(deleted).toHaveBeenCalledWith(expect.objectContaining({ path: 'config.ts', confirmed: true }));
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
    await expect(screen.queryByRole('dialog')).toBeNull();
  },
});

/** Deleting a committed file goes on to its commit. */
export const DeleteFile = meta.story({
  decorators: [withToasts],
  beforeEach: deleting(true),
  play: async ({ canvas, canvasElement, userEvent }) => {
    const screen = within(canvasElement.ownerDocument.body);
    await userEvent.click((await canvas.findAllByText('config.ts'))[0]);
    await userEvent.click(await canvas.findByRole('button', { name: 'More actions' }));
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Delete file' }));
    const ask = within(await screen.findByRole('alertdialog', { name: 'Delete File' }));
    await userEvent.click(ask.getByRole('button', { name: 'Delete file' }));
    const commit = within(await screen.findByRole('dialog', { name: 'Commit' }));
    await waitFor(() => expect(commit.getByRole('textbox', { name: 'Commit message' })).toHaveValue('Delete config.ts'));
    await expect(screen.queryByRole('alertdialog')).toBeNull();
  },
});
