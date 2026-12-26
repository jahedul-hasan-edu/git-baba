import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { readBranches, readWorktrees } from '../src/renderer/services/repoLists';

const invoke = vi.fn();
const asked = () => invoke.mock.calls.map(([channel, req]) => `${channel} ${req.repoId}`);

describe('repository lists', () => {
  beforeEach(() => {
    invoke.mockReset().mockImplementation(async () => ({ ok: true, data: [] }));
    vi.stubGlobal('window', { gitGuardian: { invoke } });
  });
  afterEach(() => vi.unstubAllGlobals());

  it('reads once for everyone who asks at the same moment', async () => {
    await Promise.all([readWorktrees('r1'), readWorktrees('r1'), readBranches('r1'), readBranches('r1')]);
    expect(asked()).toEqual(['git:worktrees r1', 'git:branches r1']);
  });

  it('keeps repositories apart', async () => {
    await Promise.all([readBranches('r1'), readBranches('r2')]);
    expect(asked()).toEqual(['git:branches r1', 'git:branches r2']);
  });

  it('never joins a read that is still running from before', async () => {
    let finish!: (answer: unknown) => void;
    invoke.mockImplementationOnce(() => new Promise((done) => (finish = done)));
    const before = readBranches('r1');
    await Promise.resolve();
    const changed = [{ name: 'main' }];
    invoke.mockImplementationOnce(async () => ({ ok: true, data: changed }));
    expect(await readBranches('r1')).toEqual(changed);
    finish({ ok: true, data: [] });
    expect(await before).toEqual([]);
  });

  it('gives a failure to everyone who asked, and tries again next time', async () => {
    invoke.mockImplementationOnce(async () => ({ ok: false, error: { message: 'busy' } }));
    const both = await Promise.allSettled([readBranches('r1'), readBranches('r1')]);
    expect(both.map((r) => r.status)).toEqual(['rejected', 'rejected']);
    await expect(readBranches('r1')).resolves.toEqual([]);
  });
});
