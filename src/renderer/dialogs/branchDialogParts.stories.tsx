import { expect, fn } from 'storybook/test';
import preview from '../../../.storybook/preview';
import { CONFIGURED } from '../services/configuredAuth';
import { Footer } from './branchDialogParts';

const meta = preview.meta({
  component: Footer,
  tags: ['ai-generated'],
  decorators: [
    (Story) => (
      <div className="modal-footer">
        <Story />
      </div>
    ),
  ],
  args: { auth: CONFIGURED, busy: false, disabled: false, label: 'Create & Publish', onCancel: fn(), onRun: fn() },
});

export const Default = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole('button', { name: 'Create & Publish' }));
    await expect(args.onRun).toHaveBeenCalledOnce();
  },
});

export const Danger = meta.story({ args: { danger: true, label: 'Authenticate & Delete' } });

export const Busy = meta.story({
  args: { busy: true },
  play: async ({ canvas }) => {
    await expect(canvas.getByRole('button', { name: 'Create & Publish' })).toHaveAttribute('aria-busy', 'true');
    await expect(canvas.getByRole('button', { name: 'Cancel' })).toBeDisabled();
  },
});
