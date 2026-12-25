import { expect, waitFor } from 'storybook/test';
import { backend, inApp, pending, status } from '../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../.storybook/busy';
import preview from '../../../../.storybook/preview';
import { CodePage } from './CodePage';

const branch = 'feature/login-form';

const meta = preview.meta({
  component: CodePage,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen' },
  beforeEach: () =>
    backend({
      'code:info': { ref: branch, current: branch, defaultBranch: 'main', branches: [branch, 'main'], remoteBranches: [], tags: [], commitCount: 0, lastCommit: null, languages: {}, readme: null },
      'git:status': status,
      'code:tree': [],
      'code:lastCommits': {},
      'code:writeFile': pending,
    }),
});

export const EmptyRepository = meta.story({
  play: async ({ canvas }) => {
    const text = await canvas.findByText('This repository is empty.');
    await waitFor(() => expect(text).toBeVisible());
  },
});

export const SavingFile = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: /Add a README/ }));
    const button = await canvas.findByRole('button', { name: 'Save & commit…' });
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

export const Loading = meta.story({
  beforeEach: () => backend({ 'code:info': pending, 'git:status': status }),
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByRole('status')).toHaveTextContent('Reading the repository'));
  },
});
