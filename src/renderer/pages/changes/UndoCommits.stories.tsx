import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, hoursAgo, inApp, pending, repo } from '../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../.storybook/busy';
import preview from '../../../../.storybook/preview';
import { UndoCommits } from './UndoCommits';

const person = { author: 'Octo Dev', email: 'octo@example.com' };
const commits = [
  { hash: '4f2a91c07be1', shortHash: '4f2a91c', subject: 'Validate the email field', date: hoursAgo(2), ...person },
  { hash: '7de01b2c4a10', shortHash: '7de01b2', subject: 'Add the login form', date: hoursAgo(6), ...person },
];
const leaving = [{ ...commits[0], parents: [commits[1].hash], refs: [] }];

const meta = preview.meta({
  component: UndoCommits,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '420px' } } },
  args: { repoId: repo.id, commits, onChanged: fn() },
  beforeEach: () =>
    backend({
      'graph:commit': ({ hash }) => ({ ...commits.find((c) => c.hash === hash)!, parents: ['81bd0e3'], refs: [], body: '', committer: person.author, committerEmail: person.email, committerDate: hoursAgo(2), files: [], additions: 12, deletions: 3 }) as never,
      'history:resetPreview': { branch: 'feature/login-form', detached: false, headOid: commits[0].hash, target: commits[1].hash, isAncestor: true, leaving, arriving: [], unpushed: [commits[0].hash], upstream: 'origin/feature/login-form', working: { staged: 0, unstaged: 0, untracked: 0, conflicted: 0 }, operation: null },
      'history:reset': pending,
    }),
});

export const Default = meta.story();

/** Undoing commits that are on the remote asks first. */
export const AlreadyPushed = meta.story({
  beforeEach: ({ args }) =>
    backend({
      'graph:commit': ({ hash }) => ({ ...args.commits.find((c) => c.hash === hash)!, parents: ['81bd0e3'], refs: [], body: '', files: [] }) as never,
      'history:resetPreview': { branch: 'feature/login-form', detached: false, headOid: commits[0].hash, target: commits[1].hash, isAncestor: true, leaving, arriving: [], unpushed: [], upstream: 'origin/feature/login-form', working: { staged: 0, unstaged: 0, untracked: 0, conflicted: 0 }, operation: null },
      'history:reset': pending,
    }),
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click((await canvas.findAllByRole('button', { name: /undo/i }))[0]);
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('alertdialog', { name: 'These commits were already pushed' }));
    await waitFor(() => expect(dialog.getByRole('button', { name: 'Cancel' })).toHaveFocus());
    const button = dialog.getByRole('button', { name: 'Undo anyway' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});
