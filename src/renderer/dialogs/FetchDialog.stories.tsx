import { expect, fn, waitFor } from 'storybook/test';
import { backend, inApp, repo } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { withToasts } from '../../../.storybook/toasts';
import { FetchDialog } from './FetchDialog';

const meta = preview.meta({
  component: FetchDialog,
  tags: ['ai-generated'],
  decorators: [withToasts, inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '240px' } } },
  args: { repoId: repo.id, onClose: fn(), onDone: fn() },
  beforeEach: () => backend({ 'git:fetch': { remote: 'origin' } }),
});

/** No window: the toasts tell how it goes. */
export const Fetched = meta.story({
  play: async ({ args, canvas }) => {
    await waitFor(() => expect(canvas.getByText('Fetched from origin')).toBeVisible());
    await expect(args.onDone).toHaveBeenCalledOnce();
  },
});

export const Failed = meta.story({
  beforeEach: () => backend({ 'git:fetch': () => Promise.reject(new Error('offline')) }),
  play: async ({ args, canvas }) => {
    await waitFor(() => expect(canvas.getByText(/^Fetch didn't go through/)).toBeVisible());
    await expect(args.onClose).toHaveBeenCalledOnce();
  },
});
