import { useEffect, useState } from 'react';
import { expect, fn, waitFor, within } from 'storybook/test';
import { later, withLoader } from '../../../../.storybook/backend';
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

/** What it is about, in a line under the title. */
export const WithSub = meta.story({
  args: { sub: <span className="branch-pill">feature/login-form</span> },
  play: async ({ canvasElement }) => {
    const dialog = await within(canvasElement.ownerDocument.body).findByRole('dialog', { name: 'Rename branch' });
    await expect(dialog).toHaveAccessibleDescription('feature/login-form');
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

/** The work of a story, which ends when the story says so. */
let work = later();
const startWork = () => void (work = later());

/** Its action runs: it steps aside, and Baba stands in the middle of the app. */
export const Working = meta.story({
  args: { busy: true, working: 'Renaming feature/login-form' },
  play: async ({ canvasElement }) => {
    await expectLoader(canvasElement.ownerDocument.body, 'Renaming feature/login-form');
  },
});

/** The action fails: the dialog is back with what was typed, where the cursor was, and says why. */
export const BackAfterFailure = meta.story({
  beforeEach: startWork,
  render: function Render(args) {
    const [busy, setBusy] = useState(false);
    const [error, setError] = useState('');
    const rename = async () => {
      setBusy(true);
      await work.promise;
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
    work.resolve();
    await waitFor(() => expect(input).toBeVisible(), { timeout: 3000 });
    await expect(input).toHaveValue('main');
    await expect(input).toHaveFocus();
    await expect(body).toHaveTextContent('A branch with this name already exists.');
  },
});

/** A dialog over another one: both step aside and come back, and the cursor returns to the one on top. */
export const OverAnotherDialog = meta.story({
  beforeEach: startWork,
  render: function Render(args) {
    const [busy, setBusy] = useState(false);
    const check = async () => {
      setBusy(true);
      await work.promise;
      setBusy(false);
    };
    return (
      <>
        <Modal {...args} />
        <Modal title="Add account" size="sm" onClose={() => undefined} busy={busy} working="Checking the account">
          <div className="field">
            <label htmlFor="account-name">Account</label>
            <input id="account-name" type="text" onKeyDown={(e) => e.key === 'Enter' && void check()} />
          </div>
        </Modal>
      </>
    );
  },
  play: async ({ canvasElement, userEvent }) => {
    const body = canvasElement.ownerDocument.body;
    const input = await within(body).findByRole('textbox', { name: 'Account' });
    await userEvent.type(input, 'octo-dev{Enter}');
    await expectLoader(body, 'Checking the account');
    work.resolve();
    await waitFor(() => expect(input).toBeVisible(), { timeout: 3000 });
    await expect(input).toHaveFocus();
    await expect(within(body).getByRole('dialog', { name: 'Rename branch' })).toBeVisible();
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
  beforeEach: startWork,
  render: function Render(args) {
    const [ready, setReady] = useState(false);
    useEffect(() => void work.promise.then(() => setReady(true)), []);
    return <Modal {...args}>{ready ? args.children : <Loading size="sm" label="Checking both branches" />}</Modal>;
  },
  play: async ({ canvasElement }) => {
    const body = canvasElement.ownerDocument.body;
    await expectLoader(body, 'Checking both branches');
    work.resolve();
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
