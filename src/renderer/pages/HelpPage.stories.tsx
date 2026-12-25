import { expect, waitFor } from 'storybook/test';
import preview from '../../../.storybook/preview';
import { HelpPage } from './HelpPage';

const meta = preview.meta({ component: HelpPage, tags: ['ai-generated'], parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '620px' } } } });

export const Default = meta.story();

export const NoMatch = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.type(canvas.getByRole('searchbox'), 'zzz');
    await waitFor(() => expect(canvas.getByText('No command matches “zzz”.')).toBeVisible());
  },
});
