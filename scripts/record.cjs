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
  .map((l) => JSON.parse(l))
  // GB_RECORD_ONLY=ssh:,git:fetch records only those channels (the other channels' files are kept).
  .filter((i) => !process.env.GB_RECORD_ONLY || process.env.GB_RECORD_ONLY.split(',').some((o) => i.channel.startsWith(o)));

const version = JSON.parse(fs.readFileSync(path.join(root, 'package.json'), 'utf8')).version;
const tmp = fs.mkdtempSync(path.join(os.tmpdir(), 'gb-record-'));
// Fixture repositories the inputs refer to (ids in scripts/fixtures.cjs); paths become <fixtures>.
const { userData, home } = fixtures.build(path.join(tmp, 'fx'));
const fxRoot = path.join(tmp, 'fx');
const norm = (v) => normalize(v, [fxRoot]);
// Writes change the fixtures: each write case starts from (and leaves behind) a fresh copy.
const pristine = path.join(tmp, 'fx-pristine');
fs.cpSync(fxRoot, pristine, { recursive: true });
const reset = () => {
  fs.rmSync(fxRoot, { recursive: true, force: true });
  fs.cpSync(pristine, fxRoot, { recursive: true });
};
// What a write is checked by: its answer, then these reads (default: the repository's status).
const probesFor = (input) =>
  input.probes ?? (typeof input.payload?.repoId === 'string' ? [{ channel: 'git:status', payload: { repoId: input.payload.repoId } }] : []);
// `before`: calls that set the case up (a review, a change made after it). The case's payload
// may say "$confirmationId": the last confirmationId (or pull's reviewId) those calls returned.
const withConfirmation = (payload, id) => JSON.parse(JSON.stringify(payload ?? null).split('"$confirmationId"').join(JSON.stringify(id ?? 'none')));
const runWrite = async (input) => {
  reset();
  let confirmationId = null;
  for (const b of input.before ?? []) {
    const r = await call(b.channel, withConfirmation(b.payload, confirmationId));
    const id = r?.data?.confirmationId ?? r?.data?.reviewId;
    if (typeof id === 'string') confirmationId = id;
  }
  await call('history:clear'); // the original keeps its history in memory
  const res = await call(input.channel, withConfirmation(input.payload, confirmationId));
  const after = [];
  for (const p of probesFor(input)) {
    const r = await call(p.channel, p.payload);
    // History entries carry a random id; what matters is the entry itself.
    if (p.channel === 'history:list' && Array.isArray(r?.data)) r.data = r.data.map(({ id, ...e }) => e);
    after.push({ channel: p.channel, req: p.payload ?? null, res: r });
  }
  reset();
  return { res, after };
};

const child = spawn(runtime, [entry], {
  // Fixed commit dates: commits made by a case get the same ids on every run (gate.rs does the same).
  // The fixture home: SSH keys and global git settings are never the real ones.
  env: { ...process.env, ...fixtures.homeEnv(home), ELECTRON_RUN_AS_NODE: '1', GB_RECORD_DIR: '', GIT_AUTHOR_DATE: '2024-06-01T00:00:00Z', GIT_COMMITTER_DATE: '2024-06-01T00:00:00Z' },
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

// "$fixtures" in a request: the fixtures folder of this run (recorded as written; gate.rs does the same).
const withFixtures = (payload) => JSON.parse(JSON.stringify(payload ?? null).split('$fixtures').join(JSON.stringify(fxRoot).slice(1, -1)));
const call = (channel, payload) =>
  new Promise((resolve) => {
    const id = nextId++;
    pending.set(id, (res) => {
      pending.delete(id);
      resolve(res);
    });
    send({ t: 'call', id, channel, payload: withFixtures(payload) });
  });

(async () => {
  send({ t: 'init', userData, key: crypto.randomBytes(32).toString('base64'), version, secretsDir: 'secrets-tauri' });
  const byChannel = new Map();
  let unstable = 0;
  for (const input of inputs) {
    const run = input.write ? () => runWrite(input) : async () => ({ res: await call(input.channel, input.payload) });
    const a = await run();
    const b = await run();
    if (JSON.stringify(norm(a)) !== JSON.stringify(norm(b))) {
      unstable++;
      console.warn(`unstable, left out: ${input.channel} ${JSON.stringify(input.payload ?? null)}`);
      if (process.env.GB_RECORD_DEBUG) console.warn(JSON.stringify(norm(a)) + '\n---\n' + JSON.stringify(norm(b)));
      continue;
    }
    if (!byChannel.has(input.channel)) byChannel.set(input.channel, []);
    const c = { channel: input.channel, req: input.payload ?? null, res: norm(a.res) };
    if (a.after) c.after = norm(a.after);
    if (input.before) c.before = input.before;
    byChannel.get(input.channel).push(c);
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
