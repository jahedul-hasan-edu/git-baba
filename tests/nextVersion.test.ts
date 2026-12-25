import { createRequire } from 'node:module';
import { describe, expect, it } from 'vitest';

const { nextVersion } = createRequire(import.meta.url)('../scripts/next-version.cjs') as {
  nextVersion: (current: string, tags: string[], bump?: string) => string;
};

/** Tags of the versions before the restart at 1.0.0. */
const old = ['v1.0.3', 'v1.1.0', 'v1.1.1', 'v1.1.2', 'v1.1.3', 'v1.2.0', 'v1.2.1', 'v2.0.0', 'v3.0.0', 'v4.0.0', 'v4.0.2'];

describe('nextVersion', () => {
  it('starts at 1.0.0, whatever was released before', () => {
    expect(nextVersion('1.0.0', old)).toBe('1.0.0');
  });
  it('adds a patch once the version is released', () => {
    expect(nextVersion('1.0.0', [...old, 'v1.0.0'])).toBe('1.0.1');
  });
  it('skips numbers an older release used', () => {
    expect(nextVersion('1.0.2', [...old, 'v1.0.2'])).toBe('1.0.4');
    expect(nextVersion('1.0.4', [...old, 'v1.0.4'], 'minor')).toBe('1.1.4');
    expect(nextVersion('1.0.4', [...old, 'v1.0.4'], 'major')).toBe('2.0.1');
  });
  it('refuses an unknown bump', () => {
    expect(() => nextVersion('1.0.0', ['v1.0.0'], 'huge')).toThrow('unknown bump');
  });
});
