import { useState } from 'react';
import { expect, fn } from 'storybook/test';
import { expectBusyAfter } from '../../../../.storybook/busy';
import preview from '../../../../.storybook/preview';
import { Button, IconButton } from './Button';
import { Icon } from './Icon';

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

export const Disabled = meta.story({ args: { disabled: true } });

export const IconOnly = meta.story({
  render: () => (
    <IconButton label="Close">
      <Icon name="close" size={14} />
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
