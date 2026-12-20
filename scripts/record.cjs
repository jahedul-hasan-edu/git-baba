// npm run record — records what the original backend answers for every input in
// src-tauri/cases/inputs.jsonl, into src-tauri/cases/recorded/<channel>.jsonl.
//
// The original runs headless (the Node sidecar) against a throw-away data folder. Each input
// runs twice; a case whose two answers differ is unstable (a clock, a random id) and is left
// out, with a note, instead of making the gate flaky.
'use strict';
const { spawn, spawnSync } = require('node:child_process');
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
// Keep mtimes, as the gate's copy does, so the copied index stays fresh like a real repository's.
fs.cpSync(fxRoot, pristine, { recursive: true, preserveTimestamps: true });
const reset = () => {
  // Retries: on Windows a file another program has just opened (a virus scan) is briefly locked.
  try {
    fs.rmSync(fxRoot, { recursive: true, force: true, maxRetries: 10, retryDelay: 200 });
  } catch (e) {
    if (!process.env.GB_RECORD_TRACE) throw e;
    // Which programs were started lately (one of them holds the folder).
    spawnSync('powershell', ['-NoProfile', '-Command', "Get-CimInstance Win32_Process | Where-Object { $_.CreationDate -gt (Get-Date).AddMinutes(-3) } | Select-Object ProcessId,ParentProcessId,Name,CommandLine | Format-List"], { stdio: 'inherit' });
    throw e;
  }
  fs.cpSync(pristine, fxRoot, { recursive: true, preserveTimestamps: true });
};
// What a write is checked by: its answer, then these reads (default: the repository's status).
const probesFor = (input) =>
  input.probes ?? (typeof input.payload?.repoId === 'string' ? [{ channel: 'git:status', payload: { repoId: input.payload.repoId } }] : []);
// `before`: calls that set the case up (a review, a change made after it). The case's payload
// may say "$confirmationId": the last confirmationId (or pull's reviewId) those calls returned.
// "$backupRef": the last backupRef they returned (undo of a removed file).
const withConfirmation = (payload, id, backup) =>
  JSON.parse(JSON.stringify(payload ?? null).split('"$confirmationId"').join(JSON.stringify(id ?? 'none')).split('"$backupRef"').join(JSON.stringify(backup ?? 'none')));
const runWrite = async (input) => {
  // The original keeps notifications in memory: those cases start from a fresh process.
  if (input.channel.startsWith('notify:')) await stopOriginal();
  reset();
  if (input.channel.startsWith('notify:')) startOriginal();
  let confirmationId = null;
  let backupRef = null;
  for (const b of input.before ?? []) {
    const r = await call(b.channel, withConfirmation(b.payload, confirmationId, backupRef));
    const id = r?.data?.confirmationId ?? r?.data?.reviewId;
    if (typeof id === 'string') confirmationId = id;
    if (typeof r?.data?.backupRef === 'string') backupRef = r.data.backupRef;
  }
  history = [];
  const res = await call(input.channel, withConfirmation(input.payload, confirmationId, backupRef));
  const after = [];
  for (const p of probesFor(input)) {
    // The original hands its history to Rust (`history.add`): what it sent is the history.
    const r = p.channel === 'history:list' ? { ok: true, data: [...history] } : await call(p.channel, p.payload);
    // History entries carry a random id; what matters is the entry itself.
    if (p.channel === 'history:list' && Array.isArray(r?.data)) r.data = r.data.map(({ id, ...e }) => e);
    after.push({ channel: p.channel, req: p.payload ?? null, res: r });
  }
  // `after`: steps that undo what the original keeps in memory across the reset (the active account).
  for (const a of input.after ?? []) await call(a.channel, a.payload);
  reset();
  return { res, after };
};

// No credential helper: the original adopts sign-ins "this PC already has" (git credential fill for the
// fixture accounts), which must never reach the user's own credential store. The gate sets the same.
const NO_CREDENTIAL_HELPER = { GIT_CONFIG_COUNT: '1', GIT_CONFIG_KEY_0: 'credential.helper', GIT_CONFIG_VALUE_0: '' };

// The local GitHub stand-in, and its throw-away CA for the original's fetch (NODE_EXTRA_CA_CERTS).
const caFile = path.join(tmp, 'standin-ca.pem');
fs.writeFileSync(caFile, JSON.parse(fs.readFileSync(path.join(__dirname, 'fixture-github-tls.json'), 'utf8')).ca);
const standinReady = require('./github-standin.cjs').start();

let child;
let history = [];
const send = (m) => child.stdin.write(JSON.stringify(m) + '\n');
const pending = new Map();
let nextId = 1;

function startOriginal() {
  child = spawn(runtime, [entry], {
    // Fixed commit dates: commits made by a case get the same ids on every run (gate.rs does the same).
    // The fixture home: SSH keys and global git settings are never the real ones.
    env: { ...process.env, ...fixtures.homeEnv(home), NODE_EXTRA_CA_CERTS: caFile, ...NO_CREDENTIAL_HELPER, ELECTRON_RUN_AS_NODE: '1', GB_RECORD_DIR: '', GIT_AUTHOR_DATE: '2024-06-01T00:00:00Z', GIT_COMMITTER_DATE: '2024-06-01T00:00:00Z' },
    stdio: ['pipe', 'pipe', 'inherit'],
  });
  readline.createInterface({ input: child.stdout }).on('line', (line) => {
    let m;
    try {
      m = JSON.parse(line);
    } catch {
      return;
    }
    if (m.t === 'result') pending.get(m.id)?.(m.res);
    if (m.t === 'host' && m.method === 'history.add') history.unshift(m.args[0]);
    // Headless: no clipboard, dialogs or windows.
    if (m.t === 'host') send({ t: 'hostReply', id: m.id, ok: false, error: 'headless recording' });
  });
  // The fixture secrets key: the saved sign-in of the stand-in's account is encrypted with it.
  send({ t: 'init', userData, key: fixtures.SECRETS_KEY, version, secretsDir: 'secrets-tauri' });
}

const stopOriginal = () =>
  new Promise((resolve) => {
    child.once('exit', resolve);
    child.stdin.end();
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
  const standin = await standinReady;
  startOriginal();
  const byChannel = new Map();
  let unstable = 0;
  for (const input of inputs) {
    if (process.env.GB_RECORD_TRACE) console.warn(`case: ${input.channel} ${JSON.stringify(input.payload ?? null).slice(0, 200)}`);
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
  standin.closeAllConnections();
  standin.close();
  fs.rmSync(tmp, { recursive: true, force: true });
})();
