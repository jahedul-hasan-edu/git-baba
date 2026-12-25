import { expect, waitFor } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { Loading } from './Loading';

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

/** In a card, or a part of a dialog. */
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
