import { expect, fn } from 'storybook/test';
import { inApp, repo, status } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { CleanSlate } from './CleanSlate';

const meta = preview.meta({
  component: CleanSlate,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { repoId: repo.id, status },
});

export const InSync = meta.story();

export const ReadyToPush = meta.story({
  args: { status: { ...status, ahead: 2 } },
  play: async ({ canvas, userEvent }) => {
    const asked = fn((e: Event) => (e as CustomEvent).detail);
    window.addEventListener('gb:repo-dialog', asked, { once: true });
    await userEvent.click(await canvas.findByRole('button', { name: 'Push 2' }));
    await expect(asked).toHaveReturnedWith('push');
  },
});

export const Diverged = meta.story({ args: { status: { ...status, ahead: 2, behind: 1 } } });

export const Unpublished = meta.story({ args: { status: { ...status, upstream: null } } });

export const DetachedHead = meta.story({ args: { status: { ...status, branch: null, detached: true, upstream: null } } });

export const Compact = meta.story({ args: { compact: true } });
