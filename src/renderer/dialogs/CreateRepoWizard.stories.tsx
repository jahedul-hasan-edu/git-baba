import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, pending, repo } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { withToasts } from '../../../.storybook/toasts';
import type { CreateRepoState, RepoSummary, StepStatus, WorkflowStep } from '../../shared/types';
import { CreateRepoWizard } from './CreateRepoWizard';

const beacon: RepoSummary = { ...repo, id: 'r2', name: 'beacon', path: 'C:\\work\\beacon', branch: 'main', remoteUrl: 'https://github.com/octo-dev/beacon.git', changeCount: 0 };

const LABELS = {
  authenticate: 'Authenticate GitHub',
  'validate-account': 'Validate account',
  'validate-name': 'Validate repository name',
  'create-github': 'Create GitHub repository',
  'init-local': 'Create local Git repository',
  'configure-remote': 'Configure remote',
  'status-check': 'Initial status check',
};

/** A creation on GitHub that got as far as its default branch. */
const creation = (publish: Partial<WorkflowStep>, ready: StepStatus, rest: Partial<CreateRepoState>): CreateRepoState => ({
  workflowId: 'w1',
  phase: 'done',
  steps: [
    ...Object.entries(LABELS).map(([id, label]) => ({ id, label, status: 'done' as const })),
    { id: 'publish', label: 'Publish default branch', status: 'done', ...publish },
    { id: 'ready', label: 'Ready', status: ready },
  ],
  summary: { account: 'octo-dev', owner: 'octo-dev', name: 'beacon', visibility: 'private', localPath: beacon.path, localOnly: false },
  githubUrl: 'https://github.com/octo-dev/beacon',
  repoId: beacon.id,
  publishedBranch: null,
  incomplete: null,
  fixes: [],
  ...rest,
});

const published = creation({ detail: 'main → origin/main' }, 'done', { publishedBranch: 'main' });
const later = creation({ status: 'skipped', detail: 'Publish it from the repository' }, 'done', {});
const refused = creation(
  {
    status: 'failed',
    error: {
      code: 'permission-denied',
      title: 'Permission Denied',
      message: 'The credentials were accepted, but they do not allow this operation on the repository.',
      reasons: ['The token does not have write access to this repository'],
      actions: ['review-auth'],
    },
  },
  'pending',
  { phase: 'failed', incomplete: 'The repository is created. Only its default branch is not on GitHub yet.', fixes: [{ id: 'publish-later', label: 'Publish later' }] },
);
const signInAgain = creation({ status: 'pending' }, 'pending', { ...refused, phase: 'awaiting-auth', steps: refused.steps.map((s) => (s.id === 'authenticate' ? { ...s, status: 'pending' } : s)), fixes: [] });

/** Creates beacon on GitHub, which ends as `result`. */
const creates = (result: CreateRepoState) =>
  backend({
    'dialog:pickDirectory': { path: beacon.path, selectionId: 's1' } as never,
    'repo:list': [repo, beacon],
    'repo:updateSettings': beacon,
    'accounts:cliStatus': { installed: false, host: 'github.com', logins: [] } as never,
    'create:start': { ...result, phase: 'awaiting-auth' },
    'create:authenticate': result,
    'create:retry': signInAgain,
    'create:fix': later,
    'create:cancel': { ...result, phase: 'cancelled', fixes: [] },
  });

/** Fills the form and presses Create. */
async function create(canvasElement: HTMLElement, userEvent: { click: (el: Element) => Promise<void> }) {
  const body = within(canvasElement.ownerDocument.body);
  const button = await body.findByRole('button', { name: 'Create' });
  await userEvent.click(body.getByTitle('Choose folder'));
  await waitFor(() => expect(button).toBeEnabled());
  await userEvent.click(button);
  return body;
}

const meta = preview.meta({
  component: CreateRepoWizard,
  tags: ['ai-generated'],
  decorators: [withToasts, inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '560px' } } },
  args: { onClose: fn(), onCreated: fn() },
  beforeEach: () => backend({ 'dialog:pickDirectory': { path: 'C:\\work\\beacon', selectionId: 's1' } as never, 'create:start': pending }),
});

export const OnGitHub = meta.story({
  play: async ({ canvasElement }) => {
    await expect(await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Create' })).toBeDisabled();
  },
});

/** On this computer only. The folder gives the name. */
export const CreatingLocally = meta.story({
  args: { from: 'local' },
  play: async ({ canvasElement, userEvent }) => {
    const body = within(canvasElement.ownerDocument.body);
    const button = await body.findByRole('button', { name: 'Create' });
    await userEvent.click(body.getByTitle('Choose folder'));
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

/** Its default branch is on GitHub as soon as the repository is there. */
export const Published = meta.story({
  beforeEach: () => creates(published),
  play: async ({ args, canvasElement, userEvent }) => {
    const body = await create(canvasElement, userEvent);
    await waitFor(() => expect(body.getByText('Created beacon · main published')).toBeVisible());
    await expect(args.onCreated).toHaveBeenCalledWith(expect.objectContaining({ id: 'r2' }));
    await expect(args.onClose).toHaveBeenCalledOnce();
  },
});

/** The repository is there, only the branch was refused. */
export const PublishRefused = meta.story({
  beforeEach: () => creates(refused),
  play: async ({ canvasElement, userEvent }) => {
    const body = await create(canvasElement, userEvent);
    await waitFor(() => expect(body.getByText('Permission Denied')).toBeVisible());
    await expect(body.getByRole('button', { name: 'Publish later' })).toBeEnabled();
    await expect(body.getByRole('button', { name: 'Retry' })).toBeEnabled();
  },
});

/** Retry asks for another sign-in. */
export const SignInAgain = meta.story({
  beforeEach: () => creates(refused),
  play: async ({ canvasElement, userEvent }) => {
    const body = await create(canvasElement, userEvent);
    await userEvent.click(await body.findByRole('button', { name: 'Retry' }));
    await waitFor(() => expect(body.getByRole('button', { name: 'Authenticate' })).toBeVisible());
  },
});

export const PublishLater = meta.story({
  beforeEach: () => creates(refused),
  play: async ({ args, canvasElement, userEvent }) => {
    const body = await create(canvasElement, userEvent);
    await userEvent.click(await body.findByRole('button', { name: 'Publish later' }));
    await waitFor(() => expect(body.getByText('beacon is ready.')).toBeVisible());
    await expect(args.onCreated).toHaveBeenCalledOnce();
  },
});
