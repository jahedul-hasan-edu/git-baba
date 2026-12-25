import { useState } from 'react';
import { expect, fn, waitFor, within } from 'storybook/test';
import { withLoader } from '../../../../.storybook/backend';
import { expectLoader } from '../../../../.storybook/busy';
import preview from '../../../../.storybook/preview';
import { Button } from './Button';
import { Loading } from './Loading';
import { Modal } from './Modal';
import { Notice } from './Notice';

const meta = preview.meta({
  component: Modal,
  tags: ['ai-generated'],
  decorators: [withLoader],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '360px' } } },
  args: {
    title: 'Rename branch',
    size: 'sm',
    onClose: fn(),
    children: (
      <div className="field">
        <label htmlFor="branch-name">New name</label>
        <input id="branch-name" type="text" defaultValue="feature/login-form" />
      </div>
    ),
    footer: (
      <>
        <Button>Cancel</Button>
        <Button variant="main">Rename</Button>
      </>
    ),
  },
});

export const Default = meta.story({
  play: async ({ args, canvasElement, userEvent }) => {
    const body = canvasElement.ownerDocument.body;
    await waitFor(() => expect(body.querySelector('#branch-name')).toHaveFocus());
    await userEvent.keyboard('{Escape}');
    await expect(args.onClose).toHaveBeenCalledOnce();
  },
});

/** Something was typed: closing asks first. */
export const AsksBeforeDiscarding = meta.story({
  args: { dirty: true },
  play: async ({ args, canvasElement, userEvent }) => {
    const body = canvasElement.ownerDocument.body;
    await waitFor(() => expect(body.querySelector('#branch-name')).toHaveFocus());
    await userEvent.keyboard('{Escape}');
    await expect(body).toHaveTextContent('Discard what you typed?');
    await expect(args.onClose).not.toHaveBeenCalled();
  },
});

/** Its action runs: it steps aside, and Baba stands in the middle of the app. */
export const Working = meta.story({
  args: { busy: true, working: 'Renaming feature/login-form' },
  play: async ({ canvasElement }) => {
    await expectLoader(canvasElement.ownerDocument.body, 'Renaming feature/login-form');
  },
});

/** The action fails: the dialog is back with what was typed, where the cursor was, and says why. */
export const BackAfterFailure = meta.story({
  render: function Render(args) {
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState('');
    const rename = async () => {
      setBusy(true);
      await new Promise((done) => setTimeout(done, 400));
      setError('A branch with this name already exists.');
      setBusy(false);
    };
    return (
      <Modal {...args} busy={busy} working="Renaming feature/login-form">
        {error && <Notice tone="danger">{error}</Notice>}
        <div className="field">
          <label htmlFor="branch-name">New name</label>
          <input id="branch-name" type="text" onKeyDown={(e) => e.key === 'Enter' && void rename()} />
        </div>
      </Modal>
    );
  },
  play: async ({ canvasElement, userEvent }) => {
    const body = canvasElement.ownerDocument.body;
    const input = await within(body).findByRole('textbox', { name: 'New name' });
    await userEvent.type(input, 'main{Enter}');
    await expectLoader(body, 'Renaming feature/login-form');
    await expect(input).not.toHaveFocus();
    await waitFor(() => expect(input).toBeVisible(), { timeout: 3000 });
    await expect(input).toHaveValue('main');
    await expect(input).toHaveFocus();
    await expect(body).toHaveTextContent('A branch with this name already exists.');
  },
});

/** It opens once its first load is done. Until then Baba is in the middle of the app, and Escape still cancels. */
export const FirstLoad = meta.story({
  args: { children: <Loading size="sm" label="Checking both branches" /> },
  play: async ({ args, canvasElement, userEvent }) => {
    await expectLoader(canvasElement.ownerDocument.body, 'Checking both branches');
    await userEvent.keyboard('{Escape}');
    await expect(args.onClose).toHaveBeenCalledOnce();
  },
});

/** Loaded: the dialog shows, and the cursor is in its first field. */
export const Loaded = meta.story({
  render: function Render(args) {
    const [ready, setReady] = useState(false);
    if (!ready) setTimeout(() => setReady(true), 400);
    return <Modal {...args}>{ready ? args.children : <Loading size="sm" label="Checking both branches" />}</Modal>;
  },
  play: async ({ canvasElement }) => {
    const body = canvasElement.ownerDocument.body;
    await expectLoader(body, 'Checking both branches');
    await waitFor(() => expect(body.querySelector('#branch-name')).toHaveFocus(), { timeout: 3000 });
    await expect(within(body).getByRole('dialog', { name: 'Rename branch' })).toBeVisible();
    await waitFor(() => expect(body.querySelector('.app-loader')).toBeNull());
  },
});

/** The person is busy elsewhere, such as on GitHub: it stays on screen and can't be closed. */
export const Locked = meta.story({
  args: { locked: true },
  play: async ({ args, canvasElement, userEvent }) => {
    const dialog = within(canvasElement.ownerDocument.body);
    await waitFor(() => expect(dialog.getByRole('button', { name: 'Close' })).toBeDisabled());
    await userEvent.keyboard('{Escape}');
    await expect(args.onClose).not.toHaveBeenCalled();
    await expect(dialog.getByRole('dialog', { name: 'Rename branch' })).toBeVisible();
  },
});
