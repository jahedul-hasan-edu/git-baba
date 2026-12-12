// node scripts/check-bridge.cjs — the sign-in bridge (src-tauri/src/ported/auth.rs ↔ src/main/sidecar.ts)
// against the real original: the messages Rust sends for methods the gate cannot cover (they
// need the original's secrets), on a fresh fixture copy. Nothing goes over the network.
'use strict';
const { spawn } = require('node:child_process');
const crypto = require('node:crypto');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const readline = require('node:readline');
const { runtime, entry } = require('./sidecar-env.cjs');
const { build } = require('./fixtures.cjs');

const dir = fs.mkdtempSync(path.join(os.tmpdir(), 'gb-bridge-'));
const { userData } = build(dir);
const child = spawn(runtime, [entry], { env: { ...process.env, ELECTRON_RUN_AS_NODE: '1' }, stdio: ['pipe', 'pipe', 'inherit'] });
const pending = new Map();
let next = 1;
readline.createInterface({ input: child.stdout }).on('line', (line) => {
  const m = JSON.parse(line);
  if (m.t === 'result') pending.get(m.id)?.(m.res);
});
const send = (m) => child.stdin.write(JSON.stringify(m) + '\n');
const auth = (req) => new Promise((resolve) => { const id = next++; pending.set(id, resolve); send({ t: 'auth', id, req }); });

let failures = 0;
const check = (name, ok, detail) => {
  console.log(`${ok ? 'pass' : 'FAIL'}  ${name}${ok ? '' : `\n      ${JSON.stringify(detail).slice(0, 400)}`}`);
  if (!ok) failures++;
};

(async () => {
  send({ t: 'init', userData, key: crypto.randomBytes(32).toString('base64'), version: 'check', secretsDir: 'secrets-check' });
  const gh = { repoId: 'fixtureGitHub01', remoteUrl: 'https://github.com/octo/app.git', purpose: 'push', operation: 'Push', sshCommandConfigured: false };

  // Not a GitHub repository with an account: a token for one does get checked against GitHub's API.
  const other = { ...gh, repoId: 'fixtureMain01', remoteUrl: 'https://example.com/team/app.git' };
  const pat = await auth({ op: 'resolve', ...other, auth: { method: 'pat', username: 'me', token: 'tok_check123' } });
  const header = pat.data?.env?.['GIT_CONFIG_KEY_1'];
  check('typed token: env for one run, credential helpers off',
    pat.ok && header === 'http.https://example.com/.extraHeader' && pat.data.env.GIT_CONFIG_VALUE_0 === '' && pat.data.secrets.includes('tok_check123') && !pat.data.description.includes('tok_check123'), pat);
  const done = await auth({ op: 'cleanup', handle: pat.data?.handle });
  check('cleanup: nothing to revoke for a token', done.ok && done.data.revoked === null, done);
  const again = await auth({ op: 'cleanup', handle: pat.data?.handle });
  check('cleanup twice is harmless', again.ok && again.data.revoked === null, again);

  const ssh = await auth({ op: 'resolve', ...gh, auth: { method: 'ssh', keySource: 'file', keyHandle: 'saved' } });
  check('saved SSH key: that key only, fingerprint in the description, SSH address for this run',
    ssh.ok && /-i .*id_fixture.*IdentitiesOnly=yes/.test(ssh.data.env.GIT_SSH_COMMAND) && /SHA256:/.test(ssh.data.description) && ssh.data.transportUrl === 'git@github.com:octo/app.git', ssh);
  await auth({ op: 'cleanup', handle: ssh.data?.handle });

  const configured = await auth({ op: 'resolve', ...gh, auth: { method: 'configured' } });
  check('saved-settings sign-in with nothing set: the original\'s own error', !configured.ok && configured.error.code === 'auth-required' && configured.error.actions.includes('open-settings'), configured);

  const account = await auth({ op: 'resolve', ...gh, auth: { method: 'pat', useAccount: true } });
  check('account sign-in without a session: sign in first', !account.ok && account.error.code === 'session-required', account);

  const saved = await auth({ op: 'resolve', ...gh, auth: { method: 'pat', useSaved: true } });
  check('saved token while saved credentials are off', !saved.ok && saved.error.code === 'auth-input', saved);

  const status = await auth({ op: 'secretsStatus', repoId: 'fixtureGitHub01' });
  check('saved-secrets status', status.ok && status.data.pat === false && status.data.githubAppKey === false, status);

  const bad = await auth({ op: 'nope' });
  check('unknown request is refused', !bad.ok && bad.error.code === 'bridge', bad);

  child.stdin.end();
  fs.rmSync(dir, { recursive: true, force: true });
  console.log(failures ? `${failures} check(s) failed` : 'bridge: all checks passed');
  process.exit(failures ? 1 : 0);
})();
