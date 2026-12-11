// npm run tauri:dev — builds the original backend, then starts the Tauri shell with the
// sidecar pointed at it. Extra arguments go to `tauri dev`.
'use strict';
const { spawnSync, spawn } = require('node:child_process');
const { root, runtime, entry } = require('./sidecar-env.cjs');

const tsc = spawnSync('npx', ['tsc', '-p', 'tsconfig.main.json'], { cwd: root, stdio: 'inherit', shell: true });
if (tsc.status !== 0) process.exit(tsc.status ?? 1);

const child = spawn('npx', ['tauri', 'dev', ...process.argv.slice(2)], {
  cwd: root,
  stdio: 'inherit',
  shell: true,
  env: { ...process.env, GB_SIDECAR_RUNTIME: runtime, GB_SIDECAR_ENTRY: entry },
});
child.on('exit', (code) => process.exit(code ?? 0));
