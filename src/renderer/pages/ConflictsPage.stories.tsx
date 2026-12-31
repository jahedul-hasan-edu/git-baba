import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, hoursAgo, inApp, pending, status } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import preview from '../../../.storybook/preview';
import { ConflictsPage } from './ConflictsPage';

const file = { path: 'src/login/Form.tsx', state: 'conflicted' as const, conflictCode: 'UU', changed: false, hasMarkers: true, canUndo: false };
const content = ['const label =', '<<<<<<< HEAD', "  'Sign in';", '=======', "  'Log in';", '>>>>>>> main', ''].join('\n');
const answers = {
  'conflict:overview': { operation: 'merge' as const, current: 'feature/login-form', incoming: 'main', currentRef: null, incomingRef: null, files: [file] },
  'conflict:get': { path: file.path, content, hasMarkers: true, binary: false, conflictCode: 'UU', explanation: 'Both sides changed the same lines.', oursLabel: 'feature/login-form', theirsLabel: 'main' },
};

const meta = preview.meta({
  component: ConflictsPage,
  tags: ['ai-generated'],
  decorators: [
    (Story) => (
      <div className="content flush">
        <Story />
      </div>
    ),
    inApp,
  ],
  parameters: { layout: 'fullscreen' },
  args: { status: { ...status, operation: 'merge', conflicted: [{ path: file.path, kind: 'conflicted' as never, area: 'conflicted' as never, conflictCode: 'UU' }] }, reload: fn(async () => undefined) },
  beforeEach: () => backend(answers),
});

export const ToResolve = meta.story({
  play: async ({ canvas }) => {
    await waitFor(() => expect(canvas.getByText('0 of 1 conflict resolved')).toBeVisible());
  },
});

/** Conflicts from switching branches with changes can be undone. */
export const UndoingSwitch = meta.story({
  args: { status: { ...status, conflicted: [{ path: file.path, kind: 'conflicted' as never, area: 'conflicted' as never, conflictCode: 'UU' }] }, switchSession: { from: 'develop', to: 'feature/login-form', stashOid: 'a41c', stashExists: true, startedAt: hoursAgo(1) } },
  beforeEach: () => backend({ ...answers, 'conflict:overview': { ...answers['conflict:overview'], operation: null }, 'git:switchUndo': pending }),
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Undo switch' }));
    const dialog = within(await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Undo bringing your changes' }));
    const button = dialog.getByRole('button', { name: 'Undo' });
    await waitFor(() => expect(button).toBeEnabled());
    await expectBusyAfter(button, () => userEvent.click(button));
  },
});

const wrote = fn().mockName('conflict:write');
const took = fn().mockName('conflict:takeSide');

/** Saving a file that is not UTF-8 would replace its accented letters, so one side is kept whole. */
export const NotUtf8 = meta.story({
  beforeEach: () => {
    wrote.mockClear();
    took.mockClear();
    backend({
      ...answers,
      'conflict:get': { ...answers['conflict:get'], content: `// caf\uFFFD\n${content}`, notUtf8: true },
      'conflict:write': (req) => void wrote(req),
      'conflict:takeSide': (req) => void took(req),
      'conflict:markResolved': undefined,
      'conflict:prepareContinue': pending,
    });
  },
  play: async ({ canvas, userEvent }) => {
    await waitFor(() => expect(canvas.getByText('Not UTF-8 text: keep one side, or resolve it in your editor and stage it.')).toBeVisible());
    await expect(canvas.queryByRole('radio', { name: 'Both' })).toBeNull();
    await userEvent.click(canvas.getByRole('button', { name: 'File actions' }));
    await canvas.findByRole('menuitem', { name: 'Current for this file' });
    await expect(canvas.queryByRole('menuitem', { name: 'Edit manually' })).toBeNull();
    await expect(canvas.queryByRole('menuitem', { name: 'Both for this file' })).toBeNull();
    await userEvent.click(canvas.getByRole('menuitem', { name: 'Current for this file' }));
    const confirm = canvas.getByRole('button', { name: 'Confirm merge' });
    await waitFor(() => expect(confirm).toBeEnabled());
    await userEvent.click(confirm);
    await waitFor(() => expect(took).toHaveBeenCalledWith(expect.objectContaining({ path: file.path, side: 'ours' })));
    await expect(wrote).not.toHaveBeenCalled();
  },
});
