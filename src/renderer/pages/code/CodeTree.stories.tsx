import { expect, fn, waitFor } from 'storybook/test';
import { backend, inApp, repo } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { CodeTree } from './CodeTree';

const meta = preview.meta({
  component: CodeTree,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { repoId: repo.id, viewRef: 'main', activePath: 'README.md', changes: new Map([['README.md', 'modified']]), onOpen: fn(), onDir: fn(), onHide: fn() },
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
