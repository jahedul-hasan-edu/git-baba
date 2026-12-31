import type { IconName } from '../ui/Icon';

const ICONS: Record<string, IconName> = {
  PowerShell: 'powershell',
  'Command Prompt': 'cmd',
  'Git Bash': 'git-bash',
  zsh: 'zsh',
  bash: 'bash',
  fish: 'fish',
};

/** The icon of a shell, by its name. Another login shell gets the general terminal icon. */
export const shellIcon = (name: string): IconName => ICONS[name] ?? 'terminal';
