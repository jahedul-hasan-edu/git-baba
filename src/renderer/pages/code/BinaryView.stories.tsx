import { expect } from 'storybook/test';
import { backend, inApp, repo } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { BinaryView, ImageStage } from './BinaryView';

const pixel = 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR42mNk+M9QDwADhgGAWjR9awAAAABJRU5ErkJggg==';

const meta = preview.meta({
  component: BinaryView,
  subcomponents: { ImageStage },
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { docs: { story: { inline: false, height: '420px' } } },
  args: { repoId: repo.id, gitRef: 'main', path: 'assets/logo.png' },
  beforeEach: () => backend({ 'code:bytes': ({ path }) => ({ path, size: 70, base64: pixel, tooLarge: false }) }),
});

export const Image = meta.story({
  play: async ({ canvas, userEvent }) => {
    const choices = await canvas.findAllByRole('radio');
    await userEvent.click(choices[choices.length - 1]);
    await expect(choices[choices.length - 1]).toBeChecked();
  },
});

export const OtherFile = meta.story({ args: { path: 'dist/harbor.bin' }, beforeEach: () => backend({ 'code:bytes': ({ path }) => ({ path, size: 6, base64: 'TVqQAAMA', tooLarge: false }) }) });
