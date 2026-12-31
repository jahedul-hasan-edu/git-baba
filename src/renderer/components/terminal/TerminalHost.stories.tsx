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
  beforeEach: ({ parameters }) => {
    backend({
      ...(parameters.path && { 'repo:list': [{ ...repo, path: parameters.path }] }),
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
    const gitBash = await screen.findByRole('menuitem', { name: 'Git Bash' });
    const drawing = gitBash.querySelector('.ui-menu-ico path')!.getAttribute('d');
    await userEvent.click(gitBash);
    await waitFor(() => expect([...canvasElement.querySelectorAll('.term-tab-name')].map((t) => t.textContent)).toEqual(['PowerShell', 'Git Bash · 2']));
    // A tab has the icon of its shell.
    const [first, second] = [...canvasElement.querySelectorAll('.term-tab-ic path')].map((x) => x.getAttribute('d'));
    await expect(second).toBe(drawing);
    await expect(first).not.toBe(drawing);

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

const openMany = async (canvasElement: HTMLElement, userEvent: { click: (el: Element) => Promise<void> }, n: number) => {
  const button = await within(canvasElement).findByRole('button', { name: 'Terminal' });
  for (let i = 1; i <= n; i++) {
    await userEvent.click(button);
    await waitFor(() => expect(canvasElement.querySelectorAll('.term-split')).toHaveLength(i));
  }
};

/** Up to three terminals are tabs. */
export const ThreeTerminals = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    await openMany(canvasElement, userEvent, 3);
    await expect(canvasElement.querySelectorAll('.term-tab')).toHaveLength(3);
    await expect(canvas.queryByRole('button', { name: /^Terminal: / })).toBeNull();
  },
});

/** Too narrow for the tabs and the whole path: the path is cut, never a tab. */
export const LongPath = meta.story({
  globals: { viewport: { value: 'tablet' } },
  parameters: { path: 'C:/Projects/customers/northern-europe/quarterly-reports/harbor-inventory-service' },
  play: async ({ canvasElement, userEvent }) => {
    await openMany(canvasElement, userEvent, 3);
    const tabs = canvasElement.querySelector('.term-tabs')!;
    const path = canvasElement.querySelector('.term-cwd')!;
    await waitFor(() => expect(path.scrollWidth).toBeGreaterThan(path.clientWidth));
    await expect(tabs.scrollWidth).toBeLessThanOrEqual(tabs.clientWidth);
  },
});

/** With more than three the tabs become one dropdown, to switch to a terminal or close it. */
export const ManyTerminals = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    await openMany(canvasElement, userEvent, 5);
    const picker = canvas.getByRole('button', { name: 'Terminal: PowerShell · 5' });
    await userEvent.click(picker);
    const menu = within(await screen.findByRole('menu', { name: 'Terminals' }));
    await expect(menu.getAllByRole('menuitemradio')).toHaveLength(5);
    await expect(menu.getByRole('menuitemradio', { name: 'PowerShell · 5' })).toBeChecked();

    await userEvent.click(menu.getByRole('menuitemradio', { name: 'PowerShell · 2' }));
    await expect(picker).toHaveAccessibleName('Terminal: PowerShell · 2');
    await expect(screen.queryByRole('menu')).toBeNull();
    const shown = [...canvasElement.querySelectorAll<HTMLElement>('.term-split')].map((t) => t.style.display !== 'none');
    await expect(shown).toEqual([false, true, false, false, false]);

    // Closing one keeps the menu open.
    await userEvent.click(picker);
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Close PowerShell · 4' }));
    await expect(screen.getAllByRole('menuitemradio')).toHaveLength(4);
  },
});

/** Back to three: the tabs are back too. */
export const BackToTabs = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    await openMany(canvasElement, userEvent, 4);
    await userEvent.click(canvas.getByRole('button', { name: 'Terminal: PowerShell · 4' }));
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Close PowerShell · 4' }));
    await waitFor(() => expect(canvasElement.querySelectorAll('.term-tab')).toHaveLength(3));
    await expect(screen.queryByRole('menu')).toBeNull();
    await expect(canvasElement.querySelector('.term-tab.on')).toHaveTextContent('PowerShell · 3');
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

/** Split: each close button sits beside the text, never on it, with its × in the middle. */
export const SplitPanes = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    await userEvent.click(await canvas.findByRole('button', { name: 'Terminal' }));
    await canvas.findByRole('button', { name: 'Close terminal' });
    await userEvent.click(canvas.getByRole('button', { name: 'Split' }));
    const buttons = await canvas.findAllByRole('button', { name: 'Close pane' });
    await expect(buttons).toHaveLength(2);
    for (const button of buttons) {
      const box = button.getBoundingClientRect();
      const cross = button.querySelector('svg')!.getBoundingClientRect();
      await expect(Math.abs(cross.x + cross.width / 2 - (box.x + box.width / 2))).toBeLessThan(0.6);
      await expect(Math.abs(cross.y + cross.height / 2 - (box.y + box.height / 2))).toBeLessThan(0.6);
      await waitFor(() => expect(button.parentElement!.querySelector('.term-pane-body')!.getBoundingClientRect().right).toBeLessThanOrEqual(box.left));
    }
    await userEvent.hover(buttons[1]);
    await expect(canvasElement.querySelectorAll('.term-pane')).toHaveLength(2);
  },
});
