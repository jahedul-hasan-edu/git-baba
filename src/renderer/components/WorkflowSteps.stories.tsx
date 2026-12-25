import { expect } from 'storybook/test';
import preview from '../../../.storybook/preview';
import { WorkflowSteps } from './WorkflowSteps';

const meta = preview.meta({
  component: WorkflowSteps,
  tags: ['ai-generated'],
});

export const Running = meta.story({
  args: {
    steps: [
      { id: 'init', label: 'Create the local repository', status: 'done' },
      { id: 'remote', label: 'Create acme/harbor on GitHub', status: 'running', detail: 'Private repository' },
      { id: 'push', label: 'Push the first commit', status: 'pending' },
    ],
  },
  play: async ({ canvas }) => {
    await expect(canvas.getByText('Create acme/harbor on GitHub')).toBeVisible();
  },
});

export const Failed = meta.story({
  args: {
    steps: [
      { id: 'init', label: 'Create the local repository', status: 'done' },
      { id: 'remote', label: 'Create acme/harbor on GitHub', status: 'failed', detail: 'The name is already taken' },
      { id: 'push', label: 'Push the first commit', status: 'skipped' },
    ],
  },
});
