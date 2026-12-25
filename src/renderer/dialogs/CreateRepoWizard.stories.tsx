import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, inApp, pending } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { CreateRepoWizard } from './CreateRepoWizard';

const meta = preview.meta({
  component: CreateRepoWizard,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '560px' } } },
  args: { onClose: fn(), onCreated: fn() },
  beforeEach: () => backend({ 'dialog:pickDirectory': { path: 'C:\\work\\beacon', selectionId: 's1' } as never, 'create:start': pending }),
});

export const OnGitHub = meta.story({
  play: async ({ canvasElement }) => {
    await expect(await within(canvasElement.ownerDocument.body).findByRole('button', { name: 'Create' })).toBeDisabled();
  },
});

/** On this computer only. The folder gives the name. */
export const CreatingLocally = meta.story({
  args: { from: 'local' },
  play: async ({ canvasElement, userEvent }) => {
    const body = within(canvasElement.ownerDocument.body);
    const button = await body.findByRole('button', { name: 'Create' });
    await userEvent.click(body.getByTitle('Choose folder'));
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});
