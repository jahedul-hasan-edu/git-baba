/**
 * The environment for an integrated terminal: what a normal terminal would have.
 * When the app is started through npm or Volta (`npm run dev`), they add private PATH entries and
 * variables. Volta's node folder holds an `npm.ps1`, which PowerShell picks over `npm.exe` and the
 * default execution policy then blocks.
 */
export function terminalEnv(base: NodeJS.ProcessEnv): Record<string, string> {
  const env = { ...base } as Record<string, string>;
  const fromNpm = !!env.npm_lifecycle_event;
  const fromVolta = !!env._VOLTA_TOOL_RECURSION;

  if (fromNpm || fromVolta) {
    for (const key of Object.keys(env)) {
      if (key.toLowerCase() === 'path') {
        const sep = env[key].includes(';') ? ';' : ':';
        env[key] = env[key]
          .split(sep)
          .filter((dir) => {
            const d = dir.replace(/\\/g, '/').toLowerCase();
            if (fromVolta && d.includes('/volta/tools/image/')) return false;
            if (fromNpm && (/\/node_modules\/\.bin\/?$/.test(d) || /\/node-gyp-bin\/?$/.test(d))) return false;
            return true;
          })
          .join(sep);
      } else if (fromNpm && (/^npm_/i.test(key) || key === 'INIT_CWD' || key === 'NODE')) {
        delete env[key];
      }
    }
    delete env._VOLTA_TOOL_RECURSION;
  }

  delete env.ELECTRON_RUN_AS_NODE;
  env.TERM_PROGRAM = 'GitBaba';
  return env;
}
