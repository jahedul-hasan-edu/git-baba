import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, pending, repo } from '../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../.storybook/busy';
import preview from '../../../../.storybook/preview';
import { PrFixAssistant } from './PrFixAssistant';

const access = { login: 'octo-dev', host: 'github.com', owner: 'acme', name: 'harbor', ownerType: 'Organization' as const, tokenKind: 'fine-grained' as const, repoStatus: 200, repoMessage: null, role: 'write' as const, pullsReadable: true, cli: { installed: true, loggedIn: true, login: 'octo-dev', version: '2.62.0' } };

const meta = preview.meta({
  component: PrFixAssistant,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '680px' } } },
  args: { repoId: repo.id, base: 'main', head: 'feature/login-form', createWithCli: fn(pending), retry: fn(async () => null), useGitHubApp: fn(), onClose: fn() },
  beforeEach: () => backend({ 'gh:prAccessDiagnose': access }),
});

export const CreatingWithGitHubCli = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const button = await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Create pull request with gh' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

export const NewToken = meta.story({
  beforeEach: () => backend({ 'gh:prAccessDiagnose': { ...access, cli: { installed: false, loggedIn: false, login: null, version: null } } }),
  play: async ({ canvasElement }) => {
    const line = await within(canvasElement.ownerDocument.body).findByText('not installed.', { exact: false });
    await waitFor(() => expect(line).toBeVisible());
  },
});
