import { expect, fn } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { MenuSep } from '../ui/Menu';
import { Pill, PillItem } from './Pill';

const pick = fn().mockName('pick');

const meta = preview.meta({
  component: Pill,
  subcomponents: { PillItem },
  tags: ['ai-generated'],
  parameters: { docs: { story: { inline: false, height: '220px' } } },
  args: {
    label: 'Status',
    value: 'Open',
    tone: 'open',
    children: (close) => (
      <>
        <PillItem on count={12} onClick={() => (pick('open'), close())}>
          Open
        </PillItem>
        <PillItem count={3} onClick={() => (pick('draft'), close())}>
          Draft
        </PillItem>
        <MenuSep />
        <PillItem onClick={() => (pick('any'), close())}>Any status</PillItem>
      </>
    ),
  },
});

export const Default = meta.story({
  play: async ({ canvas, userEvent }) => {
    pick.mockClear();
    await userEvent.click(canvas.getByRole('button', { name: /Status/ }));
    await userEvent.click(await canvas.findByRole('menuitemradio', { name: /Draft/ }));
    await expect(pick).toHaveBeenCalledWith('draft');
    await expect(canvas.queryByRole('menu')).toBeNull();
  },
});

export const Open = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole('button', { name: /Status/ }));
    await expect(await canvas.findByRole('menuitemradio', { name: /Open/ })).toBeChecked();
  },
});

export const NotSet = meta.story({ args: { label: 'Author', value: null, tone: undefined } });
