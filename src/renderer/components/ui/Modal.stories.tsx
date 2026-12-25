import { expect, fn, waitFor } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { Button } from './Button';
import { Modal, Working } from './Modal';

const meta = preview.meta({
  component: Modal,
  tags: ['ai-generated'],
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

export const WorkingOnIt = meta.story({
  args: { locked: true, working: <Working from="feature/login-form" to="origin" label="Pushing 2 commits" /> },
});
