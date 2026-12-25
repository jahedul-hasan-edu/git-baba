import { useState } from 'react';
import { expect, fn } from 'storybook/test';
import { prFiles } from '../../../../../.storybook/prFiles';
import preview from '../../../../../.storybook/preview';
import { FilesTree } from './FilesTree';

const meta = preview.meta({
  component: FilesTree,
  tags: ['ai-generated'],
  args: { files: prFiles, filter: '', onFilter: fn(), collapsed: new Set<string>(), setCollapsed: fn(), active: prFiles[0].path, threadCounts: new Map([[prFiles[1].path, 2]]), truncated: false, onPick: fn() },
  render: function Render(args) {
    const [filter, setFilter] = useState(args.filter);
    const [collapsed, setCollapsed] = useState(args.collapsed);
    return <FilesTree {...args} filter={filter} onFilter={setFilter} collapsed={collapsed} setCollapsed={setCollapsed} />;
  },
});

export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(canvas.getByText('login.css'));
    await expect(args.onPick).toHaveBeenCalledWith('src/login/login.css');
  },
});

export const Filtering = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.type(canvas.getByRole('searchbox', { name: 'Filter changed files…' }), 'css');
    await expect(canvas.queryByText('LoginForm.tsx')).toBeNull();
  },
});
