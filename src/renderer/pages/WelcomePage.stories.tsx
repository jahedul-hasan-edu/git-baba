import { expect } from 'storybook/test';
import { backend, inWindow } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { WelcomePage } from './WelcomePage';

const meta = preview.meta({
  component: WelcomePage,
  tags: ['ai-generated'],
  decorators: [inWindow],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '560px' } } },
});

export const Default = meta.story();

/** The box recognises owner/repo, clone addresses and folders. */
export const AddressRecognised = meta.story({
  play: async ({ canvas, userEvent }) => {
    const box = await canvas.findByRole('textbox', { name: 'Repository to clone' });
    await userEvent.type(box, 'git@gitlab.com:acme/harbor.git');
    await expect(await canvas.findByRole('button', { name: /Clone\s*GitLab · acme\/harbor/ })).toBeEnabled();
  },
});

export const GitMissing = meta.story({
  beforeEach: () => backend({ 'app:info': { version: '1.0.0', platform: 'win32', gitVersion: null, encryptionAvailable: true } }),
  play: async ({ canvas }) => {
    await expect(await canvas.findByText(/Git was not found/)).toBeInTheDocument();
  },
});
