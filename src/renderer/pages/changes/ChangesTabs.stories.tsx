import { useState } from 'react';
import { expect, fn } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { ChangesTabs, type ChangesTab } from './ChangesTabs';

const meta = preview.meta({ component: ChangesTabs, tags: ['ai-generated'], args: { changes: 4, staged: 1, onChange: fn() } });

export const Default = meta.story({
  render: function Render(args) {
    const [tab, setTab] = useState<ChangesTab>('changes');
    return (
      <ChangesTabs
        {...args}
        tab={tab}
        onChange={(next) => {
          setTab(next);
          args.onChange?.(next);
        }}
      />
    );
  },
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole('radio', { name: 'Staged 1' }));
    await expect(canvas.getByRole('radio', { name: 'Staged 1' })).toBeChecked();
    await expect(args.onChange).toHaveBeenCalledWith('staged');
  },
});

/** Before the counts are known. */
export const Loading = meta.story({ args: { changes: undefined, staged: undefined, disabled: true } });
