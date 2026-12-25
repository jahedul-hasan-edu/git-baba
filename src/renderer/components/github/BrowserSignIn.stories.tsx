import { expect, fn, waitFor } from 'storybook/test';
import { backend, inApp, pending, repo } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { BrowserSignIn } from './BrowserSignIn';

const cli = { installed: true, loggedIn: false, login: null, version: '2.62.0', host: 'github.com' };

const meta = preview.meta({
  component: BrowserSignIn,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { repoId: repo.id, onDone: fn() },
  beforeEach: () =>
    backend({
      'gh:cliStatus': cli,
      'gh:browserLoginStart': { loginId: 'l1', code: 'AB12-CD34', url: 'https://github.com/login/device' },
      'gh:browserLoginWait': pending,
      'gh:browserLoginCancel': undefined,
      'app:copyText': undefined,
      'shell:openExternal': undefined,
    }),
});

/** GitHub asks for this code in the browser. */
export const WaitingForCode = meta.story({
  play: async ({ canvas, userEvent }) => {
    const start = await canvas.findByRole('button', { name: 'Sign in with GitHub in your browser' });
    await waitFor(() => expect(start).toBeEnabled());
    await userEvent.click(start);
    await expect(await canvas.findByTitle('Click to copy')).toHaveTextContent('AB12-CD34');
    await expect(canvas.getByRole('button', { name: 'Cancel' })).toBeEnabled();
  },
});

export const Refused = meta.story({
  beforeEach: () =>
    backend({
      'gh:cliStatus': cli,
      'gh:browserLoginStart': { loginId: 'l1', code: 'AB12-CD34', url: 'https://github.com/login/device' },
      'gh:browserLoginWait': { ok: false, message: 'The code expired.', login: null },
      'gh:browserLoginCancel': undefined,
      'app:copyText': undefined,
      'shell:openExternal': undefined,
    }),
  play: async ({ canvas, userEvent }) => {
    const start = await canvas.findByRole('button', { name: 'Sign in with GitHub in your browser' });
    await waitFor(() => expect(start).toBeEnabled());
    await userEvent.click(start);
    await waitFor(() => expect(canvas.getByText('The code expired.')).toBeVisible());
    await expect(canvas.getByRole('button', { name: 'Try again' })).toBeEnabled();
  },
});

export const CliMissing = meta.story({
  beforeEach: () => backend({ 'gh:cliStatus': { ...cli, installed: false, version: null } }),
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole('button', { name: 'Install GitHub CLI' })).toBeEnabled();
  },
});
