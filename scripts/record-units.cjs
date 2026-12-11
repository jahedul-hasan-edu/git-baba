// npm run record:units — runs the test suite with recording wrappers around the modules being
// ported, then writes the distinct calls to src-tauri/cases/units/<unit>.jsonl for the gate.
// Extra arguments go to vitest (e.g. a subset of test files).
'use strict';
const { spawnSync } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');

const root = path.resolve(__dirname, '..');
const outDir = path.join(root, 'src-tauri', 'cases', 'units');
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'gb-units-'));
const PER_FUNCTION = 400;

const run = spawnSync('npx', ['vitest', 'run', ...process.argv.slice(2)], {
  cwd: root,
  stdio: 'inherit',
  shell: true,
  env: { ...process.env, GB_RECORD_UNITS: tmp },
});
if (run.status !== 0) console.warn('some tests failed; recording what ran');

const byUnit = new Map();
for (const f of fs.readdirSync(tmp)) {
  const unit = f.split('.')[0];
  if (!byUnit.has(unit)) byUnit.set(unit, new Map());
  const lines = byUnit.get(unit);
  for (const line of fs.readFileSync(path.join(tmp, f), 'utf8').split('\n')) if (line) lines.set(line, JSON.parse(line).fn);
}

fs.mkdirSync(outDir, { recursive: true });
for (const [unit, lines] of byUnit) {
  const perFn = new Map();
  const kept = [];
  // Sorted, so the file only changes when the recorded behaviour does.
  for (const [line, fn] of [...lines].sort((a, b) => (a[0] < b[0] ? -1 : 1))) {
    const n = perFn.get(fn) ?? 0;
    if (n >= PER_FUNCTION) continue;
    perFn.set(fn, n + 1);
    kept.push(line);
  }
  fs.writeFileSync(path.join(outDir, `${unit}.jsonl`), kept.join('\n') + '\n');
  console.log(`${unit}: ${kept.length} cases — ${[...perFn].map(([f, n]) => `${f} ${n}`).join(', ')}`);
}
fs.rmSync(tmp, { recursive: true, force: true });
