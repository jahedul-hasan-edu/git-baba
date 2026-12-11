import * as fs from 'node:fs';
import type { HostWindow as BrowserWindow } from '../host';
import type { ApiMap } from '../../shared/api';
import type { AppContext } from '../context';
import { TerminalManager } from '../terminal/TerminalManager';
import { ValidationError } from '../util/validate';

export type TerminalChannels = 'term:create' | 'term:write' | 'term:resize' | 'term:kill' | 'term:busy';

type Handlers = { [C in TerminalChannels]: (payload: unknown) => Promise<ApiMap[C]['res']> };

let manager: TerminalManager | null = null;

export function disposeTerminals(): void {
  manager?.disposeAll();
}

const dim = (v: unknown, max: number) => (typeof v === 'number' && Number.isInteger(v) && v > 0 && v <= max ? v : null);
const termId = (v: unknown) => {
  if (typeof v !== 'string' || !/^t\d{1,9}$/.test(v)) throw new ValidationError('Invalid terminal');
  return v;
};

/** Integrated terminal: shells run in a repository's folder; output is streamed on `gg:term`. */
export function createTerminalHandlers(ctx: AppContext, getWindow: () => BrowserWindow | null): Handlers {
  manager ??= new TerminalManager((e) => {
    const w = getWindow();
    if (w && !w.isDestroyed()) w.webContents.send('gg:term', e);
  });
  const m = manager;
  const obj = (p: unknown) => (p ?? {}) as Record<string, unknown>;
  return {
    'term:create': async (payload) => {
      const p = obj(payload);
      const repo = typeof p.repoId === 'string' ? ctx.repos.get(p.repoId) : undefined;
      if (!repo) throw new ValidationError('Unknown repository');
      if (!fs.existsSync(repo.path)) throw new ValidationError('The repository folder no longer exists');
      return m.create(repo.id, repo.path, dim(p.cols, 1000) ?? 80, dim(p.rows, 500) ?? 24);
    },
    'term:write': async (payload) => {
      const p = obj(payload);
      if (typeof p.data !== 'string' || p.data.length > 1_000_000) throw new ValidationError('Invalid input');
      m.write(termId(p.id), p.data);
    },
    'term:resize': async (payload) => {
      const p = obj(payload);
      const cols = dim(p.cols, 1000);
      const rows = dim(p.rows, 500);
      if (cols && rows) m.resize(termId(p.id), cols, rows);
    },
    'term:kill': async (payload) => m.kill(termId(obj(payload).id)),
    'term:busy': async () => m.busy(),
  };
}
