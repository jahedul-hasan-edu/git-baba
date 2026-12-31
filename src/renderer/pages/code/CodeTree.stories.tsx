import { useState } from 'react';
import { expect, fn, waitFor } from 'storybook/test';
import { backend, inApp, repo } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { Button } from '../../components/ui/Button';
import type { ChangeMark } from './ChangeIcon';
import { CodeTree } from './CodeTree';

let answerRemote = () => {};

const meta = preview.meta({
  component: CodeTree,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { repoId: repo.id, viewRef: 'main', activePath: 'README.md', changes: new Map<string, ChangeMark>([['README.md', 'modified']]), onOpen: fn(), onDir: fn(), onHide: fn() },
  beforeEach: () =>
    backend({
      'code:tree': ({ path }) =>
        path === 'src'
          ? [{ name: 'main.ts', path: 'src/main.ts', type: 'file', size: 410 }]
          : [
              { name: 'src', path: 'src', type: 'dir', size: null },
              { name: 'package.json', path: 'package.json', type: 'file', size: 820 },
              { name: 'README.md', path: 'README.md', type: 'file', size: 1_640 },
            ],
    }),
});

export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByText('package.json'));
    await expect(args.onOpen).toHaveBeenCalledWith('package.json');
  },
});

export const Filtering = meta.story({
  play: async ({ canvas, userEvent }) => {
    await canvas.findByText('package.json');
    await userEvent.type(canvas.getByRole('searchbox', { name: 'Filter open folders…' }), 'read');
    await expect(canvas.queryByText('package.json')).toBeNull();
    await waitFor(() => expect(canvas.getByText('README.md')).toBeVisible());
  },
});

const long = (end: string) => ({ name: `quarterly_customer_report_for_europe_${end}`, path: `quarterly_customer_report_for_europe_${end}`, type: 'file' as const, size: 820 });

/** A changed file has its mark before the name, a folder with changes a dot. Long names lose their middle. */
export const ChangesAndLongNames = meta.story({
  args: { activePath: null, changes: new Map<string, ChangeMark>([[long('draft.xlsx').path, 'added'], ['README.md', 'modified'], ['src/main.ts', 'modified'], ['old.txt', 'deleted']]) },
  beforeEach: () =>
    backend({
      'code:tree': [{ name: 'src', path: 'src', type: 'dir', size: null }, long('draft.xlsx'), long('final.xlsx'), { name: 'old.txt', path: 'old.txt', type: 'file', size: 12 }, { name: 'README.md', path: 'README.md', type: 'file', size: 1_640 }],
    }),
  play: async ({ canvas }) => {
    const added = await canvas.findByRole('button', { name: 'New quarterly_customer_report_for_europe_draft.xlsx' });
    await waitFor(() => expect(added).toBeVisible());
    await expect(canvas.getByRole('button', { name: 'quarterly_customer_report_for_europe_final.xlsx' })).toBeVisible();
    await expect(canvas.getByRole('button', { name: 'Modified README.md' })).toBeVisible();
    await expect(canvas.getByRole('button', { name: 'Deleted old.txt' })).toBeVisible();
    await expect(canvas.getByRole('img', { name: 'Contains changes' })).toBeVisible();
  },
});

let files = ['package.json', 'README.md'];

/** A file was deleted and another one made: the tree follows, and the opened folders stay open. */
export const FollowsChanges = meta.story({
  beforeEach: () => {
    files = ['package.json', 'README.md'];
    backend({
      'code:tree': ({ path }) =>
        path === 'src'
          ? [{ name: 'main.ts', path: 'src/main.ts', type: 'file' as const, size: 410 }]
          : [{ name: 'src', path: 'src', type: 'dir' as const, size: null }, ...files.map((name) => ({ name, path: name, type: 'file' as const, size: 12 }))],
    });
  },
  render: function Changing(args) {
    const [revision, setRevision] = useState(0);
    return (
      <>
        <Button onClick={() => ((files = ['README.md', 'notes.md']), setRevision(1))}>Change files</Button>
        <CodeTree {...args} revision={revision} />
      </>
    );
  },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByText('src'));
    await canvas.findByText('main.ts');
    await userEvent.click(canvas.getByRole('button', { name: 'Change files' }));
    await waitFor(() => expect(canvas.getByText('notes.md')).toBeVisible());
    await expect(canvas.queryByText('package.json')).toBeNull();
    await expect(canvas.getByText('main.ts')).toBeVisible();
  },
});

/** Switched to the files on disk while the committed ones were still loading: their late answer doesn't replace the tree. */
export const LateAnswer = meta.story({
  beforeEach: () =>
    backend({
      'code:tree': ({ local }) => {
        const list = (name: string) => [{ name, path: name, type: 'file' as const, size: 12 }];
        return local
          ? list('on_disk.txt')
          : new Promise((done) => {
              answerRemote = () => done(list('committed.txt'));
            });
      },
    }),
  render: function Switching(args) {
    const [local, setLocal] = useState(false);
    return (
      <>
        <Button onClick={() => setLocal(true)}>Local</Button>
        <CodeTree {...args} local={local} />
      </>
    );
  },
  play: async ({ canvas, userEvent }) => {
    await canvas.findByText('Loading…');
    await userEvent.click(canvas.getByRole('button', { name: 'Local' }));
    await canvas.findByText('on_disk.txt');
    answerRemote();
    await new Promise((done) => setTimeout(done, 50));
    await expect(canvas.getByText('on_disk.txt')).toBeInTheDocument();
    await expect(canvas.queryByText('committed.txt')).toBeNull();
  },
});
