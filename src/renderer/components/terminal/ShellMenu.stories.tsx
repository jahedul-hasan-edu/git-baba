import { useRef } from 'react';
import { expect, fn, screen, waitFor } from 'storybook/test';
import { backend, inWindow, repo } from '../../../../.storybook/backend';
import preview from '../../../../.storybook/preview';
import type { TermShell } from '../../../shared/api';
import { answerConfirm, closeAll, loadShells, setMode } from '../../services/terminals';
import { Button } from '../ui/Button';
import { ShellMenu } from './ShellMenu';

const windows: TermShell[] = [
  { id: 'powershell', name: 'PowerShell', admin: true },
  { id: 'cmd', name: 'Command Prompt', admin: true },
  { id: 'git-bash', name: 'Git Bash', admin: false },
];
const mac: TermShell[] = [
  { id: 'zsh', name: 'zsh', admin: false },
  { id: 'bash', name: 'bash', admin: false },
  { id: 'fish', name: 'fish', admin: false },
];

/** The drawing before an item's name. */
const icon = (name: string) => screen.getByRole('menuitem', { name }).querySelector('.ui-menu-ico path')!.getAttribute('d');

const created = fn().mockName('term:create');
const asAdmin = fn().mockName('term:admin');
let n = 0;

const start = async (shells: TermShell[]) => {
  created.mockClear();
  asAdmin.mockClear();
  backend({
    'term:busy': {},
    'term:shells': shells,
    'term:create': (req) => {
      created(req.shell);
      return { id: `m${++n}`, cwd: repo.path, shell: shells.find((s) => s.id === req.shell)?.name ?? shells[0].name };
    },
    'term:admin': (req) => {
      asAdmin(req.shell);
      return { opened: true };
    },
    'term:write': undefined,
    'term:resize': undefined,
    'term:kill': undefined,
  });
  await loadShells();
  return () => {
    closeAll(repo.id);
    answerConfirm(true);
    setMode('closed');
  };
};

const meta = preview.meta({
  component: ShellMenu,
  tags: ['ai-generated'],
  decorators: [inWindow],
  parameters: { layout: 'fullscreen', docs: { story: { inline: false, height: '280px' } } },
  args: { repoId: repo.id, align: 'left', from: { current: null }, onClose: fn() },
  render: function Render(args) {
    const button = useRef<HTMLButtonElement>(null);
    return (
      <>
        <Button ref={button}>New terminal</Button>
        <ShellMenu {...args} from={button} />
      </>
    );
  },
  beforeEach: () => start(windows),
});

/** Only the shells of this computer. Each opens a terminal, and none is marked as selected afterwards. */
export const Default = meta.story({
  play: async ({ args, userEvent }) => {
    await userEvent.click(await screen.findByRole('menuitem', { name: 'Git Bash' }));
    await expect(args.onClose).toHaveBeenCalled();
    await waitFor(() => expect(created).toHaveBeenLastCalledWith('git-bash'));
    await expect(screen.queryByRole('menuitemradio')).toBeNull();
    await userEvent.click(screen.getByRole('menuitem', { name: 'Default PowerShell' }));
    await waitFor(() => expect(created).toHaveBeenLastCalledWith(undefined));
  },
});

/** Each shell has its own icon, the same one when it opens as administrator. "Default" has the terminal's. */
export const OwnIcons = meta.story({
  play: async () => {
    await screen.findByRole('menuitem', { name: 'Git Bash' });
    await expect(new Set(['Default PowerShell', 'PowerShell', 'Command Prompt', 'Git Bash'].map(icon)).size).toBe(4);
    await expect(icon('PowerShell (Admin)')).toBe(icon('PowerShell'));
    await expect(icon('Command Prompt (Admin)')).toBe(icon('Command Prompt'));
  },
});

/** Opens in a window of its own, so no terminal opens here. */
export const AsAdministrator = meta.story({
  play: async ({ userEvent }) => {
    await expect(await screen.findAllByRole('menuitem', { name: /Admin/ })).toHaveLength(2);
    await userEvent.click(screen.getByRole('menuitem', { name: 'Command Prompt (Admin)' }));
    await waitFor(() => expect(asAdmin).toHaveBeenCalledWith('cmd'));
    await expect(created).not.toHaveBeenCalled();
  },
});

export const OnMac = meta.story({
  beforeEach: () => start(mac),
  play: async () => {
    await expect(await screen.findAllByRole('menuitem')).toHaveLength(4);
    await expect(screen.queryByRole('menuitem', { name: /Admin/ })).toBeNull();
    await expect(new Set(['Default zsh', 'zsh', 'bash', 'fish'].map(icon)).size).toBe(4);
  },
});

/** A login shell the app doesn't know gets the general terminal icon. */
export const OtherShell = meta.story({
  beforeEach: () => start([{ id: 'shell', name: 'shell', admin: false }]),
  play: async () => {
    await screen.findByRole('menuitem', { name: 'shell' });
    await expect(icon('shell')).toBe(icon('Default shell'));
  },
});
