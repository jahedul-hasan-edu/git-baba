import { expect, fn, waitFor } from 'storybook/test';
import { backend, inApp, pending } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { SshKeyFields } from './SshKeyFields';

const meta = preview.meta({
  component: SshKeyFields,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { savedKey: null, onChange: fn() },
  beforeEach: () => backend({ 'ssh:listKeys': { directory: 'C:\\Users\\octo\\.ssh', keys: [] }, 'ssh:generateKey': pending }),
});

/** No key on this computer yet, so a new one is offered. */
export const Generating = meta.story({
  play: async ({ canvas, userEvent }) => {
    const button = await canvas.findByRole('button', { name: 'Generate' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

export const SavedKey = meta.story({
  args: { savedKey: { fileName: 'id_ed25519', path: 'C:\\Users\\octo\\.ssh\\id_ed25519', encrypted: false, fingerprint: 'SHA256:9mXk2f' } },
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByText(/id_ed25519/)).toBeVisible());
  },
});
