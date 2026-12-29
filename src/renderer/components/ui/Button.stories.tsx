import { useState } from 'react';
import { expect, fn, within } from 'storybook/test';
import { withLoader } from '../../../../.storybook/backend';
import { expectBusyAfter } from '../../../../.storybook/busy';
import preview from '../../../../.storybook/preview';
import { Button, IconButton } from './Button';
import { Icon } from './Icon';
import { Modal } from './Modal';

const meta = preview.meta({
  component: Button,
  subcomponents: { IconButton },
  tags: ['ai-generated'],
  args: { children: 'Refresh', onClick: fn() },
});

export const Main = meta.story({
  args: { variant: 'main', children: 'Commit 3 files' },
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole('button', { name: 'Commit 3 files' }));
    await expect(args.onClick).toHaveBeenCalledOnce();
  },
});

export const Neutral = meta.story();

export const Quiet = meta.story({ args: { variant: 'quiet' } });

export const Danger = meta.story({ args: { variant: 'danger', children: 'Discard changes' } });

/** The final button of a danger dialog. */
export const DangerFinal = meta.story({ args: { variant: 'danger', solid: true, children: 'Discard 3 files' } });

export const Small = meta.story({ args: { size: 'sm' } });

/** A small Baba joins the label, and the button keeps its width. */
export const Busy = meta.story({
  args: { variant: 'main', children: 'Push' },
  render: function Render(args) {
    const [busy, setBusy] = useState(false);
    return <Button {...args} busy={busy} onClick={() => setBusy(true)} />;
  },
  play: async ({ canvas, userEvent }) => {
    const button = canvas.getByRole('button', { name: 'Push' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

/** Baba takes the icon's place. */
export const BusyWithIcon = Busy.extend({ args: { icon: <Icon name="up" /> } });

export const BusySmall = Busy.extend({ args: { size: 'sm' } });

/** In a dialog: the dialog steps aside, and Baba stands in the middle of the app. */
export const BusyInADialog = Busy.extend({
  decorators: [
    (Story) => (
      <Modal title="Push" size="sm" onClose={() => undefined} footer={<Story />}>
        2 commits go to origin/main.
      </Modal>
    ),
    withLoader,
  ],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '360px' } } },
  play: async ({ canvasElement, userEvent }) => {
    const button = within(canvasElement.ownerDocument.body).getByRole('button', { name: 'Push' });
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

export const Disabled = meta.story({ args: { disabled: true } });

export const IconOnly = meta.story({
  render: () => (
    <IconButton label="Close">
      <Icon name="close" size={14} />
    </IconButton>
  ),
});

/** The buttons in the top bar of a panel, such as the one with a commit's details. */
export const Round = meta.story({
  render: () => (
    <div className="row">
      <IconButton round size="md" label="Newer commit">
        <Icon name="chevron-up" />
      </IconButton>
      <IconButton round size="md" label="Older commit" disabled>
        <Icon name="chevron-down" />
      </IconButton>
      <IconButton round size="md" label="Commit actions">
        <Icon name="dots" />
      </IconButton>
    </div>
  ),
});

/** Something that is on or off, such as "Match case". */
export const Pressed = meta.story({
  render: () => (
    <IconButton label="Match case" aria-pressed>
      Aa
    </IconButton>
  ),
});

/** Fails when the app's styles or tokens are not loaded. */
export const CssCheck = meta.story({
  args: { variant: 'main', children: 'Commit' },
  globals: { theme: 'default' },
  play: async ({ canvas }) => {
    await expect(getComputedStyle(canvas.getByRole('button', { name: 'Commit' })).backgroundColor).toBe('rgb(106, 91, 230)');
  },
});
