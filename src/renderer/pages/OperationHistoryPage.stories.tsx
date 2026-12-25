import { expect, waitFor } from 'storybook/test';
import { backend, hoursAgo, inApp } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { OperationHistoryPage } from './OperationHistoryPage';

const meta = preview.meta({
  component: OperationHistoryPage,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '520px' } } },
  beforeEach: () =>
    backend({
      'history:list': [
        { id: 'h1', at: hoursAgo(1), repoName: 'harbor', operation: 'Push', status: 'SUCCESS', summary: '2 commits to origin/feature/login-form' },
        { id: 'h2', at: hoursAgo(5), repoName: 'harbor', operation: 'Merge', status: 'FAILED', summary: 'Conflicts in 1 file' },
      ],
    }),
});

export const Default = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.type(await canvas.findByRole('searchbox', { name: 'Filter operations' }), 'merge');
    await expect(canvas.queryByText('2 commits to origin/feature/login-form')).toBeNull();
    await waitFor(() => expect(canvas.getByText('Conflicts in 1 file')).toBeVisible());
  },
});

export const NothingYet = meta.story({ beforeEach: () => backend({ 'history:list': [] }) });
