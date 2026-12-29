import { expect } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { MiddleText } from './MiddleText';

const meta = preview.meta({ component: MiddleText, tags: ['ai-generated'], args: { text: 'README.md' } });

/** With enough space every name is shown in full. */
export const Fits = meta.story({ args: { text: 'quarterly_customer_report_final.xlsx' } });

/** In a panel too small for them, long names lose their middle: the start and the ending stay readable. */
export const TooLong = meta.story({
  render: () => (
    <div className="ct">
      <MiddleText text="quarterly_customer_report_for_europe_draft.xlsx" />
      <MiddleText text="quarterly_customer_report_for_europe_final.xlsx" />
      <MiddleText text="README.md" />
    </div>
  ),
  play: async ({ canvas, canvasElement }) => {
    await expect(canvas.getByText('quarterly_customer_report_for_europe_final.xlsx')).toBeInTheDocument();
    const [start, end] = canvasElement.querySelectorAll<HTMLElement>('.ui-mid [aria-hidden]');
    await expect(start.scrollWidth).toBeGreaterThan(start.clientWidth);
    await expect(end).toHaveTextContent('aft.xlsx');
    await expect(end.scrollWidth).toBeLessThanOrEqual(end.clientWidth);
  },
});
