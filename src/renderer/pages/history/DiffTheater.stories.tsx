import { expect, fn, within } from 'storybook/test';
import { diffs, files } from '../../../../.storybook/git';
import { inApp } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { DiffTheater } from './DiffTheater';

const meta = preview.meta({
  component: DiffTheater,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '620px' } } },
  args: { files, diffs: new Map(diffs.map((d) => [d.newPath, d])), start: files[0].path, context: '4f2a91c · Validate the email field', onClose: fn() },
});

export const Default = meta.story({
  play: async ({ canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.type(await page.findByRole('searchbox', { name: 'Filter 3 files…' }), 'zzz');
    await expect(await page.findByText('No file matches “zzz”.')).toBeInTheDocument();
    await userEvent.click(page.getByRole('button', { name: 'Clear' }));
    await expect(page.queryByText('No file matches “zzz”.')).toBeNull();
  },
});

export const NothingToShow = meta.story({ args: { start: 'assets/logo.png' } });
