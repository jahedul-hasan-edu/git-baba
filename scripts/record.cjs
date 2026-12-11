// npm run record — records what the original backend answers for every input in
// src-tauri/cases/inputs.jsonl, into src-tauri/cases/recorded/<channel>.jsonl.
//
// The original runs headless (the Node sidecar) against a throw-away data folder. Each input
// runs twice; a case whose two answers differ is unstable (a clock, a random id) and is left
// out, with a note, instead of making the gate flaky.
'use strict';
const { spawn, spawnSync } = require('node:child_process');
const crypto = require('node:crypto');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const readline = require('node:readline');
const { root, runtime, entry } = require('./sidecar-env.cjs');
const { normalize } = require('./normalize.cjs');
const fixtures = require('./fixtures.cjs');

const casesDir = path.join(root, 'src-tauri', 'cases');
const inputsFile = path.join(casesDir, 'inputs.jsonl');
const outDir = path.join(casesDir, 'recorded');

if (!process.argv.includes('--no-build')) {
  const tsc = spawnSync('npx', ['tsc', '-p', 'tsconfig.main.json'], { cwd: root, stdio: 'inherit', shell: true });
  if (tsc.status !== 0) process.exit(tsc.status ?? 1);
}

const inputs = fs
  .readFileSync(inputsFile, 'utf8')
  .split(/\r?\n/)
  .filter((l) => l.trim() && !l.trim().startsWith('//'))
  .map((l) => JSON.parse(l));

const version = JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8')).version;
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'gb-record-'));
// Fixture repositories the inputs refer to (ids in scripts/fixtures.cjs); paths become <fixtures>.
const { userData } = fixtures.build(path.join(tmp, 'fx'));
const fxRoot = path.join(tmp, 'fx');
const norm = (v) => normalize(v, [fxRoot]);

const child = spawn(runtime, [entry], {
  env: { ...process.env, ELECTRON_RUN_AS_NODE: '1', GB_RECORD_DIR: '' },
  stdio: ['pipe', 'pipe', 'inherit'],
});
const send = (m) => child.stdin.write(JSON.stringify(m) + '\n');
const pending = new Map();
let nextId = 1;

readline.createInterface({ input: child.stdout }).on('line', (line) => {
  let m;
  try {
    m = JSON.parse(line);
  } catch {
    return;
  }
  if (m.t === 'result') pending.get(m.id)?.(m.res);
  // Headless: no clipboard, dialogs or windows.
  if (m.t === 'host') send({ t: 'hostReply', id: m.id, ok: false, error: 'headless recording' });
});

const call = (channel, payload) =>
  new Promise((resolve) => {
    const id = nextId++;
    pending.set(id, (res) => {
      pending.delete(id);
      resolve(res);
    });
    send({ t: 'call', id, channel, payload: payload ?? null });
  });

(async () => {
  send({ t: 'init', userData, key: crypto.randomBytes(32).toString('base64'), version, secretsDir: 'secrets-tauri' });
  const byChannel = new Map();
  let unstable = 0;
  for (const input of inputs) {
    const a = await call(input.channel, input.payload);
    const b = await call(input.channel, input.payload);
    if (JSON.stringify(norm(a)) !== JSON.stringify(norm(b))) {
      unstable++;
      console.warn(`unstable, left out: ${input.channel} ${JSON.stringify(input.payload ?? null)}`);
      continue;
    }
    if (!byChannel.has(input.channel)) byChannel.set(input.channel, []);
    byChannel.get(input.channel).push({ channel: input.channel, req: input.payload ?? null, res: norm(a) });
  }
  fs.mkdirSync(outDir, { recursive: true });
  for (const [channel, cases] of byChannel) {
    fs.writeFileSync(path.join(outDir, `${channel.replace(':', '__')}.jsonl`), cases.map((c) => JSON.stringify(c)).join('\n') + '\n');
  }
  const total = [...byChannel.values()].reduce((n, c) => n + c.length, 0);
  console.log(`recorded ${total} cases on ${byChannel.size} channels (${unstable} unstable) → ${path.relative(root, outDir)}`);
  child.stdin.end();
  fs.rmSync(tmp, { recursive: true, force: true });
})();
