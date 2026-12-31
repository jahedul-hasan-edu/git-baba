import { expect, fn, waitFor, within } from 'storybook/test';
import { backend, hoursAgo, inApp, pending, status } from '../../../.storybook/backend';
import { expectBusyAfter } from '../../../.storybook/busy';
import { withToasts } from '../../../.storybook/toasts';
import preview from '../../../.storybook/preview';
import { ApiError } from '../services/api';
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

const other = { ...file, path: 'src/login/Submit.tsx' };
const byHand = "const label = 'Continue';\n";
const changedOutside = (path: string) => new ApiError({ code: 'file-changed', title: 'File Changed', message: `${path} was changed outside Git Baba.`, reasons: [], actions: [] });

/** Another program resolved the second file after its side was picked: confirming asks, and keeps a copy of that text. */
export const ChangedOutside = meta.story({
  decorators: [withToasts],
  beforeEach: () => {
    wrote.mockClear();
    const resolved = new Set<string>();
    let changed = false;
    backend({
      ...answers,
      'conflict:overview': () => ({ ...answers['conflict:overview'], files: [file, other].map((f) => (resolved.has(f.path) ? { ...f, state: 'resolved' as const, changed: true, hasMarkers: false, canUndo: true } : f)) }),
      'conflict:get': (req) => ({ ...answers['conflict:get'], path: req.path, ...(changed && req.path === other.path ? { content: byHand, hasMarkers: false } : {}) }),
      'conflict:write': (req) => {
        wrote(req);
        if (req.path !== other.path) return undefined;
        changed = true;
        if (!req.confirmed) throw changedOutside(req.path);
        return { backupDir: 'C:\\backups\\harbor' };
      },
      'conflict:markResolved': (req) => void resolved.add(req.path),
      'conflict:prepareContinue': pending,
    });
  },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const screen = within(canvasElement.ownerDocument.body);
    await waitFor(() => expect(canvas.getByText('0 of 2 conflicts resolved')).toBeVisible());
    await userEvent.click(canvas.getByRole('radio', { name: 'Current' }));
    await userEvent.click(canvas.getByRole('button', { name: /^Next unresolved/ }));
    await canvas.findByText('Submit.tsx', { selector: '.mc-path strong' });
    await userEvent.click(canvas.getByRole('radio', { name: 'Incoming' }));
    await userEvent.click(canvas.getByRole('button', { name: 'Confirm merge' }));
    const ask = within(await screen.findByRole('alertdialog', { name: 'Overwrite File' }));
    await expect(ask.getByText(other.path)).toBeVisible();
    await userEvent.click(ask.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
    // The side stays picked, on the text it was picked for.
    await expect(canvas.getByText('2 of 2 conflicts resolved')).toBeVisible();
    await expect(canvas.getByRole('radio', { name: 'Incoming' })).toBeChecked();
    await userEvent.click(canvas.getByRole('button', { name: 'Confirm merge' }));
    const again = within(await screen.findByRole('alertdialog', { name: 'Overwrite File' }));
    await userEvent.click(again.getByRole('button', { name: 'Overwrite' }));
    await canvas.findByText(`Saved ${other.path}. Backup: C:\\backups\\harbor`);
    await expect(wrote).toHaveBeenLastCalledWith(expect.objectContaining({ path: other.path, original: content, content: "const label =\n  'Log in';\n", confirmed: true }));
    // The first file was saved once, before the question.
    await expect(wrote.mock.calls.filter(([req]) => req.path === file.path)).toHaveLength(1);
  },
});

/** The same while a conflict is edited by hand: Cancel keeps what was typed. */
export const ChangedWhileEditing = meta.story({
  decorators: [withToasts],
  beforeEach: () => {
    wrote.mockClear();
    backend({
      ...answers,
      'conflict:write': (req) => {
        wrote(req);
        if (!req.confirmed) throw changedOutside(req.path);
        return { backupDir: 'C:\\backups\\harbor' };
      },
    });
  },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const screen = within(canvasElement.ownerDocument.body);
    await userEvent.click(await canvas.findByRole('button', { name: 'File actions' }));
    await userEvent.click(await canvas.findByRole('menuitem', { name: 'Edit manually' }));
    const area = await canvas.findByDisplayValue<HTMLTextAreaElement>(/<<<<<<< HEAD/);
    await userEvent.clear(area);
    await userEvent.type(area, 'mine');
    await userEvent.click(canvas.getByRole('button', { name: 'Save' }));
    const ask = within(await screen.findByRole('alertdialog', { name: 'Overwrite File' }));
    await userEvent.click(ask.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
    await expect(area).toHaveValue('mine');
    await userEvent.click(canvas.getByRole('button', { name: 'Save' }));
    const again = within(await screen.findByRole('alertdialog', { name: 'Overwrite File' }));
    await userEvent.click(again.getByRole('button', { name: 'Overwrite' }));
    await canvas.findByText(`Saved ${file.path}. Backup: C:\\backups\\harbor`);
    await expect(wrote).toHaveBeenLastCalledWith(expect.objectContaining({ content: 'mine', original: content, confirmed: true }));
    await waitFor(() => expect(area).not.toBeInTheDocument());
  },
});
