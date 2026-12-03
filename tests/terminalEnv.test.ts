import { describe, expect, it } from 'vitest';
import { terminalEnv } from '../src/main/terminal/env';

const volta = 'C:\\Users\\me\\AppData\\Local\\Volta\\tools\\image\\node\\26.13.0';
const shim = 'C:\\Program Files\\Volta';
const bin = 'X:\\app\\node_modules\\.bin';

describe('terminalEnv', () => {
  it('drops what npm and Volta added when the app was launched through them', () => {
    const env = terminalEnv({
      Path: [bin, volta, shim].join(';'),
      npm_lifecycle_event: 'dev:electron',
      npm_config_prefix: 'x',
      INIT_CWD: 'X:\\app',
      _VOLTA_TOOL_RECURSION: '1',
      ELECTRON_RUN_AS_NODE: '1',
    });
    expect(env).toEqual({ Path: shim, TERM_PROGRAM: 'GitBaba' });
  });

  it('leaves a normally launched environment alone', () => {
    const base = { Path: [bin, volta, shim].join(';'), npm_config_registry: 'https://example.test' };
    expect(terminalEnv(base)).toEqual({ ...base, TERM_PROGRAM: 'GitBaba' });
  });
});
