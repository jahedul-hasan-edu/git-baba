import { expect, waitFor, within } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { Loading } from './Loading';
import { Modal } from './Modal';

const meta = preview.meta({
  component: Loading,
  tags: ['ai-generated'],
});

export const Page = meta.story({
  args: { label: 'Reading history' },
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByRole('status')).toBeVisible());
    await expect(canvas.getByRole('status')).toHaveTextContent('Reading history');
  },
});

/** In a card. */
export const Small = meta.story({ args: { label: 'Checking both branches', size: 'sm' } });

/** Without a line of text it still says "Loading" to screen readers. */
export const NoLabel = meta.story({
  play: async ({ canvas }) => {
    await expect(canvas.getByRole('status', { name: 'Loading' })).toBeInTheDocument();
  },
});

/** The only thing in its panel: in the middle of the full height. */
export const FillsItsPanel = meta.story({
  args: { label: 'Reading history', fill: true },
  decorators: [
    (Story) => (
      <div className="sb-window">
        <Story />
      </div>
    ),
  ],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '420px' } } },
});

/** A part of an open dialog: only the line of text, because Baba never shows in a dialog. */
export const InADialog = meta.story({
  args: { label: 'Reading your keys', size: 'sm' },
  decorators: [
    (Story) => (
      <Modal title="Accounts" flush onClose={() => undefined}>
        <Story />
      </Modal>
    ),
  ],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '360px' } } },
  play: async ({ canvasElement }) => {
    const dialog = within(canvasElement.ownerDocument.body).getByRole('dialog', { name: 'Accounts' });
    await waitFor(() => expect(within(dialog).getByRole('status')).toBeVisible());
    await expect(dialog).toHaveTextContent('Reading your keys');
    await expect(dialog.querySelector('.ui-baba, .ui-baba-mini')).toBeNull();
  },
});
