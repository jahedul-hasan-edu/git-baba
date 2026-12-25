import { expect } from 'storybook/test';
import { backend, inApp } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { SessionGate } from './common';

const meta = preview.meta({
  component: SessionGate,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen' },
  args: { what: 'Pull requests', children: 'The page behind the sign-in' },
});

export const SignedIn = meta.story({
  play: async ({ canvas }) => {
    await expect(await canvas.findByText('The page behind the sign-in')).toBeVisible();
  },
});

export const SignedOut = meta.story({
  beforeEach: () => backend({ 'session:status': null }),
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole('button', { name: 'Sign in' })).toBeDisabled();
  },
});
