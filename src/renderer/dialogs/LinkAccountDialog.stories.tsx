import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, repo } from '../../../.storybook/backend';
import preview from '../../../.storybook/preview';
import { LinkAccountDialog } from './LinkAccountDialog';

const candidate = { key: 'gh:a1', kind: 'github' as const, provider: 'github' as const, id: 'a1', login: 'octo-dev', name: 'Octo Dev', host: 'github.com', org: null, repos: 3, inUse: true };
const linked = { ...repo, account: { id: 'a2', login: 'sam-lee' } };

const meta = preview.meta({
  component: LinkAccountDialog,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '420px' } } },
  args: { repo: { ...repo, account: null }, candidates: [candidate, { ...candidate, key: 'gh:a2', id: 'a2', login: 'sam-lee', name: 'Sam Lee', inUse: false }] as never, onDone: fn() },
  beforeEach: () => backend({ 'repo:setAccount': linked }),
});

export const Default = meta.story({
  play: async ({ args, canvasElement, userEvent }) => {
    const page = within(canvasElement.ownerDocument.body);
    await userEvent.click(await page.findByRole('radio', { name: /sam-lee/ }));
    await userEvent.click(page.getByRole('button', { name: 'Use this account' }));
    await waitFor(() => expect(args.onDone).toHaveBeenCalledWith(linked));
  },
});
