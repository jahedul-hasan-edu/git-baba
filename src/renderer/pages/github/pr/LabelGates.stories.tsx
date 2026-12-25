import { fn } from 'storybook/test';
import { backend, inApp, pending, repo } from '../../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../../.storybook/busy';
import { metadata, pullRequest } from '../../../../../.storybook/github';
import preview from '../../../../../.storybook/preview';
import { LabelGates } from './LabelGates';

const meta = preview.meta({
  component: LabelGates,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { repoId: repo.id, pr: pullRequest, metadata, canWrite: true, checks: [], onChanged: fn(), onRefreshChecks: fn() },
  beforeEach: () =>
    backend({
      'gh:labelGates': [{ workflowId: 7, name: 'Label guard', path: '.github/workflows/guard.yml', requiredLabels: ['ready'], blockingLabels: [], reactsToLabeling: true, onPullRequest: true }],
      'gh:prLabels': pending,
    }),
});

export const LabelMissing = meta.story({
  play: async ({ canvas }) => {
    await canvas.findByRole('button', { name: /ready/ });
  },
});

export const AddingLabel = meta.story({
  play: async ({ canvas, userEvent }) => {
    const button = await canvas.findByRole('button', { name: /ready/ });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});
