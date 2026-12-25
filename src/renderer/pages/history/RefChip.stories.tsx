import { expect, fn, within } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { RefActionsContext, RefChip } from './RefChip';

const actions = { filter: fn().mockName('filter'), switchTo: fn().mockName('switchTo'), copy: fn().mockName('copy'), current: 'feature/login-form' };

const meta = preview.meta({
  component: RefChip,
  tags: ['ai-generated'],
  parameters: { docs: { story: { inline: false, height: '320px' } } },
  args: { name: 'main', kind: 'local', color: 'var(--accent)', remotes: ['origin'] },
  decorators: [
    (Story) => (
      <RefActionsContext.Provider value={actions}>
        <Story />
      </RefActionsContext.Provider>
    ),
  ],
});

export const Default = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    actions.filter.mockClear();
    await userEvent.click(canvas.getByText('main'));
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(within(await page.findByRole('menu', { name: 'Actions for main' })).getByRole('menuitem', { name: 'Show only this branch’s history' }));
    await expect(actions.filter).toHaveBeenCalledWith('main');
    await expect(page.queryByRole('menu')).toBeNull();
  },
});

export const Open = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(canvas.getByText('main'));
    await expect(await within(canvasElement.ownerDocument.body).findByRole('menuitem', { name: 'Merge into feature/login-form…' })).toBeInTheDocument();
  },
});

export const Head = meta.story({ args: { name: 'feature/login-form', head: true, remotes: [] } });

export const Tag = meta.story({ args: { name: 'v2.3.0', kind: 'tag', remotes: [] } });
