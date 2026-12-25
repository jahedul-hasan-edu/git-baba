import { useState } from 'react';
import { expect, fn } from 'storybook/test';
import { backend, inApp, repo, status } from '../../../.storybook/backend';
import { diffs } from '../../../.storybook/git';
import preview from '../../../.storybook/preview';
import { PublishChanges } from './PublishChanges';

const meta = preview.meta({
  component: PublishChanges,
  tags: ['ai-generated'],
  decorators: [inApp],
  args: { repoId: repo.id, branch: 'feature/login-form', canCommit: true, include: false, onInclude: fn(), message: 'Validate the email field', onMessage: fn(), onUndone: fn() },
  render: function Render(args) {
    const [include, setInclude] = useState(args.include);
    return (
      <PublishChanges
        {...args}
        include={include}
        onInclude={(next) => {
          setInclude(next);
          args.onInclude(next);
        }}
      />
    );
  },
  beforeEach: () =>
    backend({
      'git:status': { ...status, unstaged: [{ path: 'src/login/LoginForm.tsx', kind: 'modified', area: 'unstaged' }], untracked: [{ path: 'src/login/login.css', kind: 'untracked', area: 'untracked' }] },
      'git:diffFile': ({ path }) => diffs.find((d) => d.newPath === path) ?? null,
    }),
});

export const StayingHere = meta.story();

export const GoingOut = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('switch'));
    await expect(canvas.getByRole('switch', { name: /Going out/ })).toBeChecked();
    await expect(args.onInclude).toHaveBeenCalledWith(true);
  },
});

export const NotFromHere = meta.story({ args: { canCommit: false } });
