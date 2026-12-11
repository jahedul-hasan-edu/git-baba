// npm run gate — the definition of done for a ported channel: formatting, clippy with warnings
// as errors, no stubs left in the port, and every recorded case replayed and matching.
'use strict';
const { spawnSync } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');

const crate = path.resolve(__dirname, '..', 'src-tauri');
const results = [];

function step(name, cmd, args) {
  const r = spawnSync(cmd, args, { cwd: crate, stdio: 'inherit', shell: process.platform === 'win32' });
  results.push([name, r.status === 0]);
}

function noStubs() {
  const bad = [];
  const walk = (dir) => {
    for (const e of fs.readdirSync(dir, { withFileTypes: true })) {
      const p = path.join(dir, e.name);
      if (e.isDirectory()) walk(p);
      else if (p.endsWith('.rs') && /\b(todo|unimplemented)!\s*\(/.test(fs.readFileSync(p, 'utf8'))) bad.push(path.relative(crate, p));
    }
  };
  walk(path.join(crate, 'src'));
  if (bad.length) console.error(`stubs left in: ${bad.join(', ')}`);
  results.push(['no stubs', bad.length === 0]);
}

step('fmt', 'cargo', ['fmt', '--check']);
step('clippy', 'cargo', ['clippy', '--all-targets', '--', '-D', 'warnings']);
noStubs();
step('replay + tests', 'cargo', ['test', '--', '--nocapture']);

console.log('\ngate:');
for (const [name, ok] of results) console.log(`  ${ok ? 'pass' : 'FAIL'}  ${name}`);
process.exit(results.every(([, ok]) => ok) ? 0 : 1);
