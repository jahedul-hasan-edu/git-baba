import { expect, fn } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { ActionRow } from './ActionRow';
import { Badge } from './Badge';
import { Icon } from './Icon';

const meta = preview.meta({
  component: ActionRow,
  tags: ['ai-generated'],
  args: { icon: <Icon name="box" />, title: 'Stash & switch clean', note: 'Changes wait in a stash', onClick: fn() },
});

/** In a panel. */
export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole('button', { name: /^Stash & switch clean/ }));
    await expect(args.onClick).toHaveBeenCalledOnce();
  },
});

/** Its shortcut in place of the arrow. */
export const Shortcut = meta.story({ args: { icon: <Icon name="branch" />, title: 'Switch branch', note: '3 local branches', end: <kbd className="chg-kbd">Ctrl B</kbd> } });

/** The choices of a dialog: one is recommended, and one can't be used now and says why. */
export const Choices = meta.story({
  render: (args) => (
    <div className="ui-actions">
      <ActionRow {...args} size="lg" icon={<Icon name="forward" />} title="Bring changes as-is" note="Blocked: RepoNav.tsx differs on main" disabled />
      <ActionRow {...args} size="lg" icon={<Icon name="archive" />} title="Stash, switch & re-apply" note="Your changes follow you to main" variant="main" badge={<Badge tone="ok">Recommended</Badge>} />
      <ActionRow {...args} size="lg" />
    </div>
  ),
  play: async ({ canvas }) => {
    await expect(canvas.getByRole('button', { name: /^Bring changes as-is/ })).toBeDisabled();
    await expect(canvas.getByRole('button', { name: /Recommended/ })).toBeEnabled();
  },
});
