import { expect, waitFor } from 'storybook/test';
import { inApp, repo } from '../../../.storybook/backend';
import { commit, diffs, files } from '../../../.storybook/git';
import preview from '../../../.storybook/preview';
import { FileDiffList } from './FileDiffList';

const meta = preview.meta({ component: FileDiffList, tags: ['ai-generated'], decorators: [inApp], args: { repoId: repo.id, files, diffs, atCommit: commit.hash, search: '' } });

export const Default = meta.story({
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getAllByText(/LoginForm\.tsx/)[0]).toBeVisible());
  },
});

export const Searching = meta.story({ args: { search: 'grid' } });
