import { expect } from 'storybook/test';
import type { NotificationFeed } from '../../shared/types';
import { backend, hoursAgo, inApp } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { NotificationBell } from './NotificationBell';

const about = { accountId: 'a1', accountLogin: 'octo-dev', repoId: 'r1', repo: 'acme/harbor', read: false, own: false };
const feed: NotificationFeed = {
  account: { id: 'a1', login: 'octo-dev' },
  items: [
    { ...about, id: 'n1', kind: 'pr', tone: 'info', action: 'opened', subject: 'Validate the email field', number: 48, actor: 'sam-lee', at: hoursAgo(1) },
    { ...about, id: 'n2', kind: 'workflow', tone: 'failure', action: 'failed', subject: 'Build and test', ref: 'main', actor: 'sam-lee', at: hoursAgo(3) },
  ],
  total: 2,
  counts: { pr: 1, workflow: 1 },
  unread: 2,
  prefs: { desktop: true, snoozeUntil: null },
  watching: ['acme/harbor'],
  checkedAt: hoursAgo(0),
  status: 'ok',
  desktopSupported: true,
};
const read: NotificationFeed = { ...feed, unread: 0, items: feed.items.map((n) => ({ ...n, read: true })) };
const answers = (f: NotificationFeed) => () => backend({ 'notify:feed': f, 'notify:refresh': f, 'notify:markAllRead': read });

const meta = preview.meta({
  component: NotificationBell,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { docs: { story: { inline: false, height: '460px' } } },
});

export const Unread = meta.story({
  beforeEach: answers(feed),
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: '2 new notifications' }));
    await expect(await canvas.findByRole('dialog', { name: 'Notifications' })).toHaveTextContent('Validate the email field');
  },
});

export const AllRead = meta.story({ beforeEach: answers(read) });

export const Paused = meta.story({ beforeEach: answers({ ...read, status: 'snoozed', prefs: { desktop: true, snoozeUntil: hoursAgo(-8) } }) });
