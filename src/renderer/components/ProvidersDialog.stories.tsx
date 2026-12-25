import { expect, fn } from 'storybook/test';
import { inApp } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { ACCOUNTS_HUB_EVENT } from '../services/accountsHub';
import { ProviderChips, ProviderGallery } from './ProvidersDialog';

const meta = preview.meta({
  component: ProviderChips,
  subcomponents: { ProviderGallery },
  tags: ['ai-generated'],
  decorators: [inApp],
});

/** Connected providers are tinted and show their count. A click opens the accounts on that provider. */
export const Chips = meta.story({
  play: async ({ canvas, userEvent }) => {
    const opened = fn((e: Event) => (e as CustomEvent).detail);
    window.addEventListener(ACCOUNTS_HUB_EVENT, opened, { once: true });
    await userEvent.click(await canvas.findByRole('button', { name: /GitHub\s*1 connected/ }));
    await expect(opened).toHaveReturnedWith('github');
  },
});

export const Gallery = meta.story({
  render: () => <ProviderGallery />,
  play: async ({ canvas }) => {
    await expect(await canvas.findByRole('button', { name: /GitHub.*1 connected/ })).toBeEnabled();
  },
});
