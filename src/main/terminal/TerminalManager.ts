import * as path from 'node:path';
import * as fs from 'node:fs';
import type { IPty } from '@homebridge/node-pty-prebuilt-multiarch';
import { terminalEnv } from './env';

// eslint-disable-next-line @typescript-eslint/no-require-imports
const pty = require('@homebridge/node-pty-prebuilt-multiarch') as typeof import('@homebridge/node-pty-prebuilt-multiarch');

export type TermEvent =
  | { type: 'data'; id: string; data: string }
  | { type: 'exit'; id: string; code: number }
  | { type: 'busy'; id: string; busy: boolean };

interface Term {
  id: string;
  repoId: string;
  proc: IPty;
  shellName: string;
  busy: boolean;
  /** PowerShell reports idle/busy itself via OSC 633 markers. */
  integrated: boolean;
}

// PowerShell shell integration: the prompt marks "idle" (633;D), Enter marks "running" (633;C).
const PS_INTEGRATION = [
  "$global:__gbP=$function:prompt",
  "function global:prompt { [char]27+']633;D'+[char]7+(& $global:__gbP) }",
  "if (Get-Module PSReadLine) { Set-PSReadLineKeyHandler -Chord Enter -ScriptBlock { [Console]::Write([char]27+']633;C'+[char]7); [Microsoft.PowerShell.PSConsoleReadLine]::AcceptLine() } }",
].join('; ');

function defaultShell(): { file: string; args: string[]; integrated: boolean } {
  if (process.platform === 'win32') {
    const sys = process.env.SystemRoot ?? 'C:\\Windows';
    const ps = path.join(sys, 'System32', 'WindowsPowerShell', 'v1.0', 'powershell.exe');
    // Tools such as gcloud, npm and az install as .ps1 scripts, which Windows' default "Restricted" policy refuses
    // ("running scripts is disabled on this system"). RemoteSigned, for this terminal's process only: local
    // scripts run, downloaded ones still need a signature; machine settings and Group Policy are untouched.
    return { file: fs.existsSync(ps) ? ps : 'powershell.exe', args: ['-NoLogo', '-NoExit', '-ExecutionPolicy', 'RemoteSigned', '-Command', PS_INTEGRATION], integrated: true };
  }
  return { file: process.env.SHELL || (process.platform === 'darwin' ? '/bin/zsh' : '/bin/bash'), args: ['-l'], integrated: false };
}

/** Real shells (one pty each) for the integrated terminal; every terminal belongs to one repository. */
export class TerminalManager {
  private terms = new Map<string, Term>();
  private seq = 0;
  private poll: NodeJS.Timeout | null = null;

  constructor(private emit: (e: TermEvent) => void) {}

  create(repoId: string, cwd: string, cols: number, rows: number): { id: string; cwd: string; shell: string } {
    const sh = defaultShell();
    const id = `t${++this.seq}`;
    const env = terminalEnv(process.env);
    const proc = pty.spawn(sh.file, sh.args, { name: 'xterm-256color', cols, rows, cwd, env });
    const term: Term = { id, repoId, proc, shellName: path.basename(sh.file), busy: false, integrated: sh.integrated };
    this.terms.set(id, term);
    proc.onData((data) => {
      if (term.integrated) {
        const i = Math.max(data.lastIndexOf('\x1b]633;C'), data.lastIndexOf('\x1b]633;D'));
        if (i >= 0) this.setBusy(term, data[i + 6] === 'C');
      }
      this.emit({ type: 'data', id, data });
    });
    proc.onExit(({ exitCode }) => {
      this.terms.delete(id);
      this.emit({ type: 'exit', id, code: exitCode });
      this.syncPoll();
    });
    this.syncPoll();
    return { id, cwd, shell: term.shellName };
  }

  write(id: string, data: string): void {
    this.terms.get(id)?.proc.write(data);
  }

  resize(id: string, cols: number, rows: number): void {
    try {
      this.terms.get(id)?.proc.resize(Math.max(2, cols), Math.max(1, rows));
    } catch {
      /* already exited */
    }
  }

  kill(id: string): void {
    const t = this.terms.get(id);
    if (!t) return;
    this.terms.delete(id);
    try {
      t.proc.kill();
    } catch {
      /* gone */
    }
    this.syncPoll();
  }

  busy(): Record<string, boolean> {
    return Object.fromEntries([...this.terms.values()].map((t) => [t.id, t.busy]));
  }

  disposeAll(): void {
    for (const id of [...this.terms.keys()]) this.kill(id);
  }

  private setBusy(t: Term, busy: boolean): void {
    if (t.busy === busy) return;
    t.busy = busy;
    this.emit({ type: 'busy', id: t.id, busy });
  }

  /** Shells without integration: busy when the foreground process is not the shell itself (unix ptys report it). */
  private syncPoll(): void {
    const need = [...this.terms.values()].some((t) => !t.integrated);
    if (need && !this.poll) {
      this.poll = setInterval(() => {
        for (const t of this.terms.values()) {
          if (t.integrated) continue;
          let fg = '';
          try {
            fg = path.basename(t.proc.process || '');
          } catch {
            /* ignore */
          }
          this.setBusy(t, !!fg && fg !== t.shellName);
        }
      }, 1000);
    } else if (!need && this.poll) {
      clearInterval(this.poll);
      this.poll = null;
    }
  }
}
