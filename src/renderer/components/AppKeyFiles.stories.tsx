import { expect, fn, waitFor } from 'storybook/test';
import { backend } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { AppKeyFiles } from './AppKeyFiles';

const folder = 'C:\\Users\\octo\\keys';

const meta = preview.meta({
  component: AppKeyFiles,
  tags: ['ai-generated'],
  args: { value: null, onPick: fn() },
  beforeEach: () => {
    backend({ 'github:pickKeyFolder': folder, 'github:listKeyFolder': { exists: true, files: [{ fileName: 'harbor-bot.pem', path: `${folder}\\harbor-bot.pem` }] } as never });
  },
});

export const NoFolder = meta.story({
  play: async ({ args, canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole('button', { name: 'Choose folder' }));
    await userEvent.click(await canvas.findByRole('radio', { name: 'harbor-bot.pem' }));
    await expect(args.onPick).toHaveBeenCalledWith(expect.objectContaining({ fileName: 'harbor-bot.pem' }));
  },
});

export const EmptyFolder = meta.story({
  beforeEach: () => backend({ 'github:pickKeyFolder': folder, 'github:listKeyFolder': { exists: true, files: [] } as never }),
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole('button', { name: 'Choose folder' }));
    await waitFor(() => expect(canvas.getByText('No .pem files in this folder')).toBeVisible());
  },
});
