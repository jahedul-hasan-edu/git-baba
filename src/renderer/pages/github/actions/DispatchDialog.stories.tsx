import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, pending, signedInRepo } from '../../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../../.storybook/busy';
import { ghContext } from '../../../../../.storybook/github';
import preview from '../../../../../.storybook/preview';
import { DispatchDialog } from './DispatchDialog';

const meta = preview.meta({
  component: DispatchDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '720px' } } },
  args: { repoId: signedInRepo.id, ctx: ghContext, workflow: { id: 7, name: 'Nightly build', path: '.github/workflows/nightly.yml', state: 'active', url: 'https://github.com/acme/harbor/actions/workflows/nightly.yml', lastRun: null, dispatchable: true }, branches: ['main', 'feature/login-form'], tags: [], onClose: fn(), onStarted: fn() },
  beforeEach: () => backend({ 'repo:list': [signedInRepo], 'gh:dispatchInfo': { dispatchable: true, inputs: [], source: null }, 'gh:dispatch': pending }),
});

export const ChooseBranch = meta.story({
  play: async ({ canvasElement }) => {
    await waitFor(() => expect(within(canvasElement.ownerDocument.body).getByRole('button', { name: /Review & authenticate/ })).toBeEnabled(), { timeout: 3000 });
  },
});

export const Starting = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const body = within(canvasElement.ownerDocument.body);
    const next = await body.findByRole('button', { name: /Review & authenticate/ });
    await waitFor(() => expect(next).toBeEnabled(), { timeout: 3000 });
    await userEvent.click(next);
    await userEvent.click(body.getByRole('checkbox', { name: /I reviewed the ref and inputs/ }));
    const button = body.getByRole('button', { name: 'Run workflow on main' });
    await expectBusyAfter(button, () => userEvent.click(button));
    await expect(await body.findByText('Waiting for the run…', undefined, { timeout: 3000 })).toBeVisible();
  },
});
