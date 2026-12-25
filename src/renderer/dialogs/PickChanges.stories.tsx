import { useState } from 'react';
import { expect, fn, waitFor } from 'storybook/test';
import { backend, repo } from '../../../.storybook/backend';
import { branchChanges } from '../../../.storybook/git';
import preview from '../../../.storybook/preview';
import { PickChanges, type Picks } from './PickChanges';

const meta = preview.meta({
  component: PickChanges,
  tags: ['ai-generated'],
  args: { repoId: repo.id, source: 'feature/login-form', base: 'main', picks: new Map(), setPicks: fn(), onLoaded: fn() },
  render: function Render(args) {
    const [picks, setPicks] = useState<Picks>(args.picks);
    return <PickChanges {...args} picks={picks} setPicks={setPicks} />;
  },
  beforeEach: () => backend({ 'graph:branchChanges': branchChanges }),
});

export const Default = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'All' }));
    await waitFor(() => expect(canvas.getByRole('button', { name: 'None' })).toBeVisible());
  },
});

export const Filtering = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.type(await canvas.findByRole('searchbox', { name: 'Filter files…' }), 'css');
    await expect(canvas.queryByText('LoginForm.tsx')).toBeNull();
  },
});

export const NothingToPick = meta.story({
  beforeEach: () => backend({ 'graph:branchChanges': { ...branchChanges, files: [], diffs: [], commits: [] } }),
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByText('feature/login-form has no changes of its own on top of main.')).toBeVisible());
  },
});
