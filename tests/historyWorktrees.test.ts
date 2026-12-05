import * as fs from 'node:fs';
import * as os from 'node:os';
import * as path from 'node:path';
import { execFileSync } from 'node:child_process';
import { describe, expect, it } from 'vitest';
import { GitService } from '../src/main/git/GitService';

describe('history split by worktree', () => {
  it('shows worktree branches or the others', async () => {
    const dir = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'gg-hw-')));
    const git = await GitService.init(dir, 'main');
    await git.setIdentity('Test', 'test@example.com');
    const commit = async (f: string, m: string) => {
      fs.writeFileSync(path.join(dir, f), m);
      await git.stageAll();
      await git.commit(m, 'none');
    };
    await commit('a.txt', 'base');
    await git.createBranch('loose', null, true);
    await commit('b.txt', 'loose work');
    await git.switchBranch('main');
    await git.createBranch('wt-br', null, false);
    execFileSync('git', ['worktree', 'add', path.join(dir, '..', path.basename(dir) + '-wt'), 'wt-br'], { cwd: dir });
    const subjects = async (worktrees: 'only' | 'exclude') => (await git.graphLog({ scope: 'all', worktrees, limit: 50 })).commits.map((c) => c.subject);
    expect(await subjects('only')).toEqual(['base']);
    expect(await subjects('exclude')).toEqual(['loose work', 'base']);
  });
});
