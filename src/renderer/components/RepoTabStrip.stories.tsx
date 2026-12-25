import { expect, within } from 'storybook/test';
import { backend, inApp, repo } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { openTab, pruneTabs } from '../services/repoTabs';
import { RepoTabStrip } from './RepoTabStrip';

const names = ['harbor', 'harbor-docs', 'notes', 'website', 'mobile-app', 'design-tokens', 'infra', 'playground'];
const many = names.map((name, i) => ({ ...repo, id: `r${i + 1}`, name, path: `C:\\work\\${name}`, branch: i ? 'main' : repo.branch, changeCount: i ? 0 : 3 }));

const meta = preview.meta({
  component: RepoTabStrip,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '360px' } } },
  beforeEach: () => {
    backend({ 'repo:list': many });
    many.forEach((r) => openTab(r.id));
    return () => pruneTabs(new Set());
  },
});

export const Default = meta.story({
  beforeEach: () => {
    backend({ 'repo:list': [repo] });
    pruneTabs(new Set([repo.id]));
  },
});

/** Tabs that don’t fit are in a menu, where they can be opened or closed. */
export const MoreThanFit = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    const more = await canvas.findByTitle(/more open repositories/);
    await userEvent.click(more);
    const menu = await within(canvasElement.ownerDocument.body).findByRole('menu', { name: 'More repositories' });
    const before = within(menu).getAllByRole('menuitem', { name: /^Close / }).length;
    await userEvent.click(within(menu).getAllByRole('menuitem', { name: /^Close / })[0]);
    await expect(within(menu).getAllByRole('menuitem', { name: /^Close / })).toHaveLength(before - 1);
  },
});
