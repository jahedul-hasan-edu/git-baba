import { expect, waitFor } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { Baba, BabaMini } from './Baba';

const meta = preview.meta({
  component: Baba,
  subcomponents: { BabaMini },
  tags: ['ai-generated'],
});

/** The ring turns: how far along the work is, is not known. */
export const Busy = meta.story({ args: { mood: 'busy' } });

export const Done = meta.story({
  args: { mood: 'done' },
  play: async ({ canvasElement }) => {
    // The green check draws itself in.
    await waitFor(() => expect(canvasElement.querySelector('[data-part="check"]')).toHaveAttribute('stroke-dasharray', '100.00 100'));
  },
});

/** Real progress fills the ring. */
export const WithProgress = meta.story({
  args: { progress: 0.6 },
  play: async ({ canvasElement }) => {
    await waitFor(() => expect(canvasElement.querySelector('[data-part="ring"]')).toHaveAttribute('stroke-dasharray', '60.00 100'));
  },
});

export const Small = meta.story({ args: { size: 64 } });

/** As small as an icon, for a button or a line of text. */
export const Mini = meta.story({ render: () => <BabaMini /> });
