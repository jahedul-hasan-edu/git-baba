import { expect, fn } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { Breadcrumb } from './Breadcrumb';
import { Icon } from './Icon';

const back = fn().mockName('back');

const meta = preview.meta({
  component: Breadcrumb,
  tags: ['ai-generated'],
  args: {
    items: [
      { label: 'All runs', title: 'Back to all runs', icon: <Icon name="play" size={14} />, onClick: back },
      { label: 'Release #128' },
    ],
  },
});

export const Default = meta.story({
  play: async ({ canvas, userEvent }) => {
    back.mockClear();
    await expect(canvas.getByTitle('Release #128')).toHaveAttribute('aria-current', 'page');
    await userEvent.click(canvas.getByRole('button', { name: 'All runs' }));
    await expect(back).toHaveBeenCalledOnce();
  },
});

const path = [
  { label: 'demo', title: 'Repository root', icon: <Icon name="home" size={14} />, onClick: fn() },
  { label: 'src', icon: <Icon name="folder" size={14} />, onClick: fn() },
  { label: 'renderer', icon: <Icon name="folder" size={14} />, onClick: back },
  { label: 'notification_preferences_form.tsx', icon: <Icon name="file" size={14} /> },
];

export const Path = meta.story({ args: { items: path } });

/** Too narrow: the crumbs in the middle fold into "…", which goes to the last of them. Where you are stays in sight. */
export const NarrowPath = meta.story({
  args: { items: path },
  render: (args) => (
    <div className="ct">
      <div>
        <Breadcrumb {...args} />
      </div>
    </div>
  ),
  play: async ({ canvas, userEvent }) => {
    back.mockClear();
    const nav = canvas.getByRole('navigation', { name: 'Breadcrumb' });
    await expect(nav.scrollWidth).toBeLessThanOrEqual(nav.clientWidth);
    await expect(nav.scrollHeight).toBeLessThanOrEqual(nav.clientHeight);
    await expect(canvas.getByTitle('notification_preferences_form.tsx')).toBeInTheDocument();
    await userEvent.click(canvas.getByRole('button', { name: '…' }));
    await expect(back).toHaveBeenCalledOnce();
  },
});
