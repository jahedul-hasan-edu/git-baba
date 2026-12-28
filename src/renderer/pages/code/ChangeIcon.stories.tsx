import { expect } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { ChangeIcon } from './ChangeIcon';

const meta = preview.meta({ component: ChangeIcon, tags: ['ai-generated'], args: { mark: 'modified' } });

export const Modified = meta.story({
  play: async ({ canvas }) => {
    await expect(canvas.getByRole('img', { name: 'Modified' })).toBeVisible();
  },
});

export const New = meta.story({ args: { mark: 'added' } });

export const Deleted = meta.story({ args: { mark: 'deleted' } });

export const Renamed = meta.story({ args: { mark: 'renamed' } });
