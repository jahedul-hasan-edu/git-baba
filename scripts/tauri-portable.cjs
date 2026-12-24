// npm run tauri:portable — builds the Tauri app and packs it into one file:
// release/GitBaba-Portable-<version>.exe (Windows only).
// With --app <git-baba.exe> it packs that build instead of making a new one.
// Needs NSIS: set MAKENSIS, have makensis on PATH, or have run electron-builder / `tauri build`
// once (both cache a copy).
'use strict';
const { spawnSync } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');

const root = path.resolve(__dirname, '..');
const release = path.join(root, 'release');

function fail(message) {
  console.error(`tauri-portable: ${message}`);
  process.exit(1);
}

/** Every makensis.exe under `dir`, a few levels deep. */
function search(dir, depth = 4) {
  let entries;
  try {
    entries = fs.readdirSync(dir, { withFileTypes: true });
  } catch {
    return [];
  }
  return entries.flatMap((e) => {
    const p = path.join(dir, e.name);
    if (e.isDirectory()) return depth > 0 ? search(p, depth - 1) : [];
    return e.name.toLowerCase() === 'makensis.exe' ? [p] : [];
  });
}

function findMakensis() {
  if (process.env.MAKENSIS) {
    return fs.existsSync(process.env.MAKENSIS) ? process.env.MAKENSIS : fail(`MAKENSIS not found: ${process.env.MAKENSIS}`);
  }
  for (const dir of (process.env.PATH || '').split(path.delimiter)) {
    const p = path.join(dir, 'makensis.exe');
    if (dir && fs.existsSync(p)) return p;
  }
  const local = process.env.LOCALAPPDATA || '';
  const programs = process.env['ProgramFiles(x86)'] || '';
  const found = [
    ...(local ? [...search(path.join(local, 'tauri')), ...search(path.join(local, 'electron-builder', 'Cache'))] : []),
    ...(programs ? search(path.join(programs, 'NSIS'), 1) : []),
  ];
  return found[0] || fail('NSIS (makensis.exe) not found. Install it, or set MAKENSIS to its path.');
}

/** The folder holding NSIS's Stubs and Include: makensis.exe's own, or the one above Bin. */
function nsisDir(makensis) {
  const dir = path.dirname(makensis);
  return [dir, path.dirname(dir)].find((d) => fs.existsSync(path.join(d, 'Stubs')));
}

function buildApp() {
  // Under release/, which Git ignores.
  const target = path.resolve(root, process.env.CARGO_TARGET_DIR || path.join('release', 'tauri-target'));
  const build = spawnSync('npm run tauri:build -- --no-bundle', {
    cwd: root,
    stdio: 'inherit',
    shell: true,
    env: { ...process.env, CARGO_TARGET_DIR: target },
  });
  if (build.status !== 0) process.exit(build.status ?? 1);
  return path.join(target, 'release', 'git-baba.exe');
}

if (process.platform !== 'win32') fail('the portable exe can only be built on Windows.');
const makensis = findMakensis(); // before the long build, so a missing tool fails at once

const { version } = JSON.parse(fs.readFileSync(path.join(root, 'src-tauri', 'tauri.conf.json'), 'utf8'));
if (!/^\d+\.\d+\.\d+$/.test(version)) fail(`unsupported version in tauri.conf.json: ${version}`);

const appArg = process.argv.indexOf('--app');
const exe = appArg > 0 ? path.resolve(process.argv[appArg + 1] || fail('--app needs a path')) : buildApp();
if (!fs.existsSync(exe)) fail(`app not found: ${exe}`);
// tauri-build puts this DLL here for windows-gnu builds, which load it at start-up; MSVC builds link it in.
const loader = path.join(path.dirname(exe), 'WebView2Loader.dll');

fs.mkdirSync(release, { recursive: true });
const out = path.join(release, `GitBaba-Portable-${version}.exe`);
const defines = {
  VERSION: version,
  APP_EXE: exe,
  OUT_FILE: out,
  ICON_FILE: path.join(root, 'src-tauri', 'icons', 'icon.ico'),
  ...(fs.existsSync(loader) ? { LOADER_DLL: loader } : {}),
};
const dir = nsisDir(makensis);
const pack = spawnSync(
  makensis,
  ['-V2', ...Object.entries(defines).map(([k, v]) => `-D${k}=${v}`), path.join(__dirname, 'tauri-portable.nsi')],
  { cwd: root, stdio: 'inherit', env: dir ? { ...process.env, NSISDIR: dir } : process.env },
);
if (pack.error) fail(pack.error.message);
if (pack.status !== 0) process.exit(pack.status ?? 1);
console.log(`Portable app: ${out} (${(fs.statSync(out).size / 1048576).toFixed(1)} MB)`);
