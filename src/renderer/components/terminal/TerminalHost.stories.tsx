import { expect, waitFor } from 'storybook/test';
import { backend, inApp, repo } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { closeAll, setMode, toggleTerminal } from '../../services/terminals';
import { Button } from '../ui/Button';
import { TerminalHost } from './TerminalHost';

let shells = 0;

const meta = preview.meta({
  component: TerminalHost,
  tags: ['ai-generated'],
  decorators: [inApp],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '380px' } } },
  render: () => (
    <>
      <Button onClick={() => toggleTerminal(repo.id)}>Terminal</Button>
      <TerminalHost />
    </>
  ),
  beforeEach: () => {
    backend({
      'term:busy': {},
      'term:create': () => ({ id: `t${++shells}`, cwd: repo.path, shell: 'powershell' }),
      'term:write': undefined,
      'term:resize': undefined,
      'term:kill': undefined,
    });
    return () => {
      closeAll(repo.id);
      setMode('closed');
    };
  },
});

export const Docked = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Terminal' }));
    await expect(await canvas.findByRole('button', { name: 'Close terminal' })).toBeVisible();
  },
});

/** Each pane's close button shows on hover, and also when the keyboard reaches it. */
export const ClosePaneByKeyboard = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Terminal' }));
    await canvas.findByRole('button', { name: 'Close terminal' });
    await userEvent.click(canvas.getByRole('button', { name: 'Split' }));
    const [close] = await canvas.findAllByRole('button', { name: 'Close pane' });
    // The new pane takes the focus once its shell is there.
    await waitFor(() => expect(canvasElement.querySelector('.term-pane:last-child textarea')).toHaveFocus());
    close.focus();
    await waitFor(() => expect(getComputedStyle(close).opacity).toBe('1'));
    await userEvent.keyboard('{Enter}');
    await waitFor(() => expect(canvas.queryByRole('button', { name: 'Close pane' })).toBeNull());
  },
});
