import { expect } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { Avatar } from './Avatar';

const meta = preview.meta({ component: Avatar, tags: ['ai-generated'], args: { name: 'octo-dev' } });

/** 20px, in rows. */
export const InRows = meta.story();

/** 28px, next to two lines of text. */
export const NextToTwoLines = meta.story({ args: { size: 28 } });

/** 40px, for the person a page or dialog is about. */
export const Large = meta.story({ args: { size: 40 } });

/** Without a name there is still a place for it. */
export const Unknown = meta.story({ args: { name: null } });

/** Everyone keeps one colour at every size, and a bot looks like the account it is named after. */
export const SameColourEverywhere = meta.story({
  render: () => (
    <div className="row">
      <Avatar name="sam-lee" />
      <Avatar name="sam-lee" size={28} />
      <Avatar name="sam-lee[bot]" size={40} />
      <Avatar name="octo-dev" size={40} />
    </div>
  ),
  play: async ({ canvas }) => {
    const colours = [...canvas.getAllByTitle('sam-lee'), canvas.getByTitle('sam-lee[bot]')].map((el) => getComputedStyle(el).backgroundColor);
    await expect(new Set(colours).size).toBe(1);
  },
});
