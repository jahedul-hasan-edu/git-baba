import { expect, screen, waitFor } from 'storybook/test';
import { backend, inWindow, repo } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import { answerConfirm, closeAll, setMode } from '../../services/terminals';
import { TerminalButton } from './TerminalButton';
import { TerminalHost } from './TerminalHost';

let n = 0;

const meta = preview.meta({
  component: TerminalButton,
  tags: ['ai-generated'],
  decorators: [
    // At the bottom of the window with the terminal above it, as in the app.
    (Story) => (
      <div className="shell">
        <div className="grow" />
        <TerminalHost />
        <footer className="app-footer">
          <span className="spacer" />
          <Story />
        </footer>
      </div>
    ),
    inWindow,
  ],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '380px' } } },
  args: { repoId: repo.id },
  beforeEach: () => {
    backend({
      'term:busy': {},
      'term:shells': [
        { id: 'powershell', name: 'PowerShell', admin: true },
        { id: 'cmd', name: 'Command Prompt', admin: true },
        { id: 'git-bash', name: 'Git Bash', admin: false },
      ],
      'term:create': (req) => ({ id: `b${++n}`, cwd: repo.path, shell: req.shell === 'git-bash' ? 'Git Bash' : 'PowerShell' }),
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

/** No terminal yet: it offers the shells. */
export const Default = meta.story({
  play: async ({ canvas, userEvent }) => {
    const button = await canvas.findByRole('button', { name: 'Terminal' });
    await expect(button).toHaveAttribute('aria-pressed', 'false');
    await userEvent.click(button);
    await screen.findByRole('menu', { name: 'Shell' });
    await userEvent.click(button);
    await expect(screen.queryByRole('menu')).toBeNull();
    await userEvent.click(button);
    await screen.findByRole('menu', { name: 'Shell' });
  },
});

/** With a terminal it is selected, also while the panel is hidden, and a click shows or hides the panel. */
export const TerminalOpen = meta.story({
  play: async ({ canvas, canvasElement, userEvent }) => {
    const panel = () => canvasElement.querySelector('.term-dock');
    const button = await canvas.findByRole('button', { name: 'Terminal' });
    await userEvent.click(button);
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Git Bash' }));
    await waitFor(() => expect(button).toHaveAttribute('aria-pressed', 'true'));
    await expect(panel()).toBeVisible();

    await userEvent.click(button);
    await expect(panel()).toBeNull();
    await expect(screen.queryByRole('menu')).toBeNull();
    await expect(button).toHaveAttribute('aria-pressed', 'true');

    await userEvent.click(button);
    await expect(panel()).toBeVisible();
    await userEvent.click(canvas.getByRole('button', { name: 'Close terminal' }));
    await waitFor(() => expect(button).toHaveAttribute('aria-pressed', 'false'));
    await expect(panel()).toBeNull();

    await userEvent.click(button);
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Git Bash' }));
    await waitFor(() => expect(button).toHaveAttribute('aria-pressed', 'true'));
  },
});
