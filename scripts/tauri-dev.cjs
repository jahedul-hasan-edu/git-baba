// npm run tauri:dev — starts the Tauri app. With GB_FORCE_SIDECAR set, the original backend is
// built first and the app can send those channels to it. Extra arguments go to `tauri dev`.
'use strict';
const { spawnSync, spawn } = require('node:child_process');
const path = require('node:path');

const root = path.resolve(__dirname, '..');

const env = { ...process.env };
if (env.GB_FORCE_SIDECAR) {
  const { runtime, entry } = require('./sidecar-env.cjs'); // needs Electron
  const tsc = spawnSync('npx', ['tsc', '-p', 'tsconfig.main.json'], { cwd: root, stdio: 'inherit', shell: true });
  if (tsc.status !== 0) process.exit(tsc.status ?? 1);
  Object.assign(env, { GB_SIDECAR_RUNTIME: runtime, GB_SIDECAR_ENTRY: entry });
}

const child = spawn('npx', ['tauri', 'dev', ...process.argv.slice(2)], {
  cwd: root,
  stdio: 'inherit',
  shell: true,
  env,
});
child.on('exit', (code) => process.exit(code ?? 0));
