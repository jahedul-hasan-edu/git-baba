import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, pending, signedInRepo } from '../../../.storybook/backend';
import { commit, commits, diffs } from '../../../.storybook/git';
import preview from '../../../.storybook/preview';
import { PullDialog } from './PullDialog';

const incoming = { reviewId: 'v1', repoName: 'harbor', branch: 'feature/login-form', upstream: 'origin/feature/login-form', targetOid: commits[0].hash, commits: commits.slice(0, 2).map((c) => ({ ...c, body: '' })), files: diffs, report: { status: 'NO_ISSUES_DETECTED' as const, headline: 'No issues found', findings: [], flaggedFiles: [], scannedFiles: 2, partial: false, disclaimer: '' }, localChangeCount: 0, canFastForward: true, upToDate: false };

const meta = preview.meta({
  component: PullDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '620px' } } },
  args: { repoId: signedInRepo.id, onClose: fn(), onDone: fn() },
  beforeEach: () => backend({ 'repo:list': [signedInRepo], 'pull:prepare': incoming as never, 'pull:cancel': undefined as never, 'graph:commit': commit }),
});

export const Default = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    const files = await page.findByRole('tab', { name: /Files/ });
    await userEvent.click(files);
    await expect(files).toHaveAttribute('aria-selected', 'true');
    await waitFor(() => expect(page.getAllByText(/LoginForm\.tsx/)[0]).toBeVisible());
  },
});

export const Checking = meta.story({ beforeEach: () => backend({ 'repo:list': [signedInRepo], 'pull:prepare': pending, 'pull:cancel': undefined as never }) });
