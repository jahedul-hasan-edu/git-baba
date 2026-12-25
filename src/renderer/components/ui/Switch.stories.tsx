import { useState } from 'react';
import { expect, fn } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { Switch } from './Switch';

const meta = preview.meta({
  component: Switch,
  tags: ['ai-generated'],
  args: { checked: false, onChange: fn() },
  render: function Render(args) {
    const [on, setOn] = useState(args.checked);
    return (
      <label className="row">
        <Switch
          {...args}
          checked={on}
          onChange={(e) => {
            setOn(e.target.checked);
            args.onChange?.(e);
          }}
        />
        Desktop notifications
      </label>
    );
  },
});

export const Off = meta.story();

export const On = meta.story({ args: { checked: true } });

/** The label counts as part of it, and so does the space bar. */
export const Turning = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    const toggle = canvas.getByRole('switch', { name: 'Desktop notifications' });
    await userEvent.click(canvas.getByText('Desktop notifications'));
    await expect(toggle).toBeChecked();
    await userEvent.keyboard(' ');
    await expect(toggle).not.toBeChecked();
    await expect(args.onChange).toHaveBeenCalledTimes(2);
  },
});

export const Warn = meta.story({ args: { checked: true, tone: 'warn' } });

export const Danger = meta.story({ args: { checked: true, tone: 'danger' } });

export const Disabled = meta.story({ args: { disabled: true } });

export const DisabledOn = meta.story({ args: { checked: true, disabled: true } });
