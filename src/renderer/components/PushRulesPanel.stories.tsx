import { expect, fn } from 'storybook/test';
import { backend, inApp, pending, repo } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { PushRulesPanel } from './PushRulesPanel';

const meta = preview.meta({
  component: PushRulesPanel,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: {
    repoId: repo.id,
    report: {
      kind: 'ruleset', ref: 'refs/heads/main', rulesUrl: 'https://github.com/acme/harbor/rules', raw: ['remote: error: GH013: Repository rule violations found for refs/heads/main.'],
      commits: [], branch: 'main', remote: 'origin', remoteBranch: 'main', canRewrite: true,
      violations: [{ id: 'pull-request-required' as never, title: 'A pull request is required', githubMessage: 'Changes must be made through a pull request.', explanation: 'This branch only takes changes through pull requests.', needed: 'Push to another branch and open a pull request.', fixes: ['push-to-branch'], locallyFixable: false, whoCanFix: null, files: [], commits: [], checks: [], unblockUrl: null, status: 'remote-only' }],
    },
    onHistoryChanged: fn(async () => undefined),
    onPushToBranch: fn(),
  },
  beforeEach: () => backend({ 'push:recheck': pending }),
});

export const PullRequestRequired = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: /Push to a new branch/ }));
    await expect(args.onPushToBranch).toHaveBeenCalledOnce();
  },
});

export const Rechecking = meta.story({
  play: async ({ canvas, userEvent }) => {
    const button = await canvas.findByRole('button', { name: 'Re-check locally' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});
