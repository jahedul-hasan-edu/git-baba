import { expect, fn, within } from 'storybook/test';
import preview from '../../../.storybook/preview';
import { Select } from './Select';

const branches = ['main', 'develop', 'feature/login-form', 'feature/search', 'fix/tray-icon', 'fix/wrong-badge', 'release/2.3', 'release/2.4', 'docs/readme'];

const meta = preview.meta({
  component: Select,
  tags: ['ai-generated'],
  args: { 'aria-label': 'Merge method', value: 'squash', onChange: fn() },
});

const methods = [
  <option key="merge" value="merge">Merge commit</option>,
  <option key="squash" value="squash">Squash and merge</option>,
  <option key="rebase" value="rebase">Rebase and merge</option>,
];

export const Default = meta.story({
  args: { children: methods },
  play: async ({ args, canvas, canvasElement, userEvent }) => {
    await userEvent.click(canvas.getByRole('button', { name: 'Merge method' }));
    await userEvent.click(await within(canvasElement.ownerDocument.body).findByRole('option', { name: /Rebase/ }));
    await expect(args.onChange).toHaveBeenCalledWith({ target: { value: 'rebase' } });
  },
});

/** More than 7 options: the list gets a search box. */
export const BranchesWithSearch = meta.story({
  args: { 'aria-label': 'Base branch', kind: 'branch', value: 'main', children: branches.map((b) => <option key={b}>{b}</option>) },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const body = within(canvasElement.ownerDocument.body);
    await userEvent.click(canvas.getByRole('button', { name: 'Base branch' }));
    await userEvent.type(await body.findByPlaceholderText('Search 9 options…'), 'release');
    await expect(body.getAllByRole('option')).toHaveLength(2);
  },
});

export const Disabled = meta.story({ args: { children: methods, disabled: true } });
