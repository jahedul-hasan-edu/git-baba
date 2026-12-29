import { expect, mocked, screen, waitFor, within } from 'storybook/test';
import { backend, inApp, repo } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { call } from '../../services/api';
import { answerConfirm, closeAll, openShell, setMode } from '../../services/terminals';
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
      <Button onClick={() => void openShell(repo.id, 'default')}>Terminal</Button>
      <TerminalHost />
    </>
  ),
  beforeEach: () => {
    backend({
      'term:busy': {},
      'term:shells': [
        { id: 'powershell', name: 'PowerShell', admin: true },
        { id: 'git-bash', name: 'Git Bash', admin: false },
      ],
      'term:create': (req) => ({ id: `t${++shells}`, cwd: repo.path, shell: req.shell === 'git-bash' ? 'Git Bash' : 'PowerShell' }),
      'term:write': undefined,
      'term:resize': undefined,
      'term:kill': undefined,
    });
    return () => {
      closeAll(repo.id);
      answerConfirm(true);
      setMode('closed');
    };
  },
});

export const Docked = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Terminal' }));
    await expect(await canvas.findByRole('button', { name: 'Close terminal' })).toBeVisible();
    await expect(canvas.getByText('PowerShell')).toBeVisible();
  },
});

/** Plus offers the shells, also in the expanded terminal. */
export const NewTerminal = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Terminal' }));
    await canvas.findByRole('button', { name: 'Close terminal' });
    await userEvent.click(canvas.getByRole('button', { name: 'New terminal' }));
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Git Bash' }));
    await waitFor(() => expect([...canvasElement.querySelectorAll('.term-tab-name')].map((t) => t.textContent)).toEqual(['PowerShell', 'Git Bash · 2']));

    await userEvent.click(canvas.getByRole('button', { name: 'Expand' }));
    const dialog = within(await screen.findByRole('dialog', { name: /^Terminal/ }));
    await userEvent.click(dialog.getByRole('button', { name: 'New terminal' }));
    const menu = await screen.findByRole('menu', { name: 'Shell' });
    const { left, top, width } = menu.getBoundingClientRect();
    await expect(menu).toContainElement(document.elementFromPoint(left + width / 2, top + 20) as HTMLElement);
    // Escape closes the menu, not the terminal under it.
    await userEvent.keyboard('{Escape}');
    await expect(menu).not.toBeInTheDocument();
    await expect(screen.getByRole('dialog', { name: /^Terminal/ })).toBeVisible();
  },
});

/** With more terminals than fit, the newest is in view and plus stays where it is. */
export const ManyTerminals = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    const button = await canvas.findByRole('button', { name: 'Terminal' });
    for (let i = 1; i <= 12; i++) {
      await userEvent.click(button);
      await waitFor(() => expect(canvasElement.querySelectorAll('.term-tab')).toHaveLength(i));
    }
    const inView = (el: Element) => {
      const { left, top, width, height } = el.getBoundingClientRect();
      return el.contains(document.elementFromPoint(left + width / 2, top + height / 2));
    };
    await waitFor(() => expect(inView(canvasElement.querySelector('.term-tab.on')!)).toBe(true));
    await expect(inView(canvas.getByRole('button', { name: 'New terminal' }))).toBe(true);
  },
});

/** The panel goes with its last terminal. */
export const CloseLast = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Terminal' }));
    await userEvent.click(await canvas.findByRole('button', { name: 'Close terminal' }));
    await waitFor(() => expect(canvasElement.querySelector('.term-dock')).toBeNull());
  },
});

/** × in the panel's corner ends every terminal, split ones too, but only after a yes. */
export const CloseAll = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    const open = await canvas.findByRole('button', { name: 'Terminal' });
    await userEvent.click(open);
    await canvas.findByRole('button', { name: 'Close terminal' });
    await userEvent.click(open);
    await waitFor(() => expect(canvasElement.querySelectorAll('.term-tab')).toHaveLength(2));
    await userEvent.click(canvas.getByRole('button', { name: 'Split' }));
    await canvas.findAllByRole('button', { name: 'Close pane' });
    const ended = () => mocked(call).mock.calls.filter(([channel]) => channel === 'term:kill').length;

    const close = canvas.getByRole('button', { name: 'Close all terminals' });
    await userEvent.click(close);
    const ask = within(await screen.findByRole('alertdialog', { name: 'Close 3 terminals' }));
    await userEvent.click(ask.getByRole('button', { name: 'Cancel' }));
    await waitFor(() => expect(screen.queryByRole('alertdialog')).toBeNull());
    await expect(canvasElement.querySelectorAll('.term-tab')).toHaveLength(2);
    await expect(ended()).toBe(0);

    await userEvent.click(close);
    await userEvent.click(within(await screen.findByRole('alertdialog')).getByRole('button', { name: 'Close all' }));
    await waitFor(() => expect(canvasElement.querySelector('.term-dock')).toBeNull());
    await expect(ended()).toBe(3);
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
