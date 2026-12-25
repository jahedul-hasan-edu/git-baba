import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, pending } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { TokenPage } from './TokenPage';

const keyFile = { fileName: 'harbor-bot.pem', path: 'C:\\keys\\harbor-bot.pem' };

const meta = preview.meta({
  component: TokenPage,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '520px' } } },
  args: { onClose: fn() },
  beforeEach: () => {
    localStorage.setItem('gb.appKeyFolder', 'C:\\keys');
    backend({
      'gh:appsList': [],
      'github:tokenList': [],
      'github:listKeyFolder': { exists: true, files: [keyFile] },
      'github:loadKeyPath': { handle: 'k1', fingerprint: 'SHA256:k1', fileName: keyFile.fileName },
      'github:detectApp': { appId: '48213', appName: 'harbor-bot', appSlug: 'harbor-bot', source: 'file-name', installationId: '9001', installationAccount: 'acme' },
      'github:discardKey': undefined as never,
      'github:generateToken': pending,
    });
  },
});

export const ChooseKey = meta.story({
  play: async ({ canvasElement }) => {
    await expect(await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Generate · 1 hour' })).toBeDisabled();
  },
});

export const Generating = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const body = within(canvasElement.ownerDocument.body);
    await userEvent.click(await body.findByRole('radio', { name: keyFile.fileName }));
    const button = body.getByRole('button', { name: 'Generate · 1 hour' });
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});
