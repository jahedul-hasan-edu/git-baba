import { expect, waitFor } from 'storybook/test';
import { inApp, repo } from '../../../../.storybook/backend';
import { commit, diffs, files } from '../../../../.storybook/git';
import preview from '../../../../.storybook/preview';
import { CommitFilesExplorer } from './CommitFilesExplorer';

const meta = preview.meta({
  component: CommitFilesExplorer,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { docs: { story: { inline: false, height: '520px' } } },
  args: { repoId: repo.id, files, diffs, atCommit: commit.hash, context: '4f2a91c · Validate the email field' },
});

export const Default = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('radio', { name: /Inline/ }));
    await userEvent.click((await canvas.findAllByText('LoginForm.tsx'))[0]);
    await userEvent.click(await canvas.findByTitle('View and file actions'));
    await expect(await canvas.findByRole('menuitemradio', { name: 'Unified' })).toBeChecked();
  },
});

export const NoMatch = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.type(await canvas.findByRole('searchbox'), 'zzz');
    await waitFor(() => expect(canvas.getByText('No files match.')).toBeVisible());
  },
});

export const Compact = meta.story({ args: { compact: true } });
