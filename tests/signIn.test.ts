import { describe, expect, it } from 'vitest';
import { parseAuthInput } from '../src/main/ipc/authInput';

describe('saved "Sign in as"', () => {
  it('accepts the configured auth input', () => {
    expect(parseAuthInput({ method: 'configured' })).toEqual({ method: 'configured' });
  });
});
