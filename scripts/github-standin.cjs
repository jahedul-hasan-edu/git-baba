'use strict';
// A local, deterministic stand-in for the GitHub API (REST under /api/v3, GraphQL at /api/graphql),
// so the recorder and the gate exercise the GitHub channels without the network or a real account.
// Stateless: every answer depends on the request only. Serves https://127.0.0.1:<port> with the
// throw-away certificate in fixture-github-tls.json; only the token in fixtures.cjs is accepted.
//
// Repository standco/widgets has the data; standco/gone does not exist. Pull request numbers pick
// the case: 1 full, 2 empty, 3 needs the lighter commits query, 4 server error, 5 token not allowed,
// 6 rate limited, 7 forbidden, 8 partial data, 9 missing, 10 rate limited (REST).
// standco/locked: pull requests are refused over GraphQL (search, lists, counts) but listed over REST.
// Searches with "label:nothing" or "mentions:nosearch" find nothing (so the list falls back to the repository's own list).
// Branches on GitHub: main, nowhere, feature, island (no common history with main).

const https = require('node:https');
const zlib = require('node:zlib');
const crypto = require('node:crypto');
const nacl = require('tweetnacl');
const { blake2b } = require('@noble/hashes/blake2.js');
const path = require('node:path');
const fs = require('node:fs');
const { STANDIN } = require('./fixtures.cjs');

const tls = JSON.parse(fs.readFileSync(path.join(__dirname, 'fixture-github-tls.json'), 'utf8'));
const OWNER = 'standco';
const NAME = 'widgets';
const HEAD = 'e285fc424154ecf66e42812da5bcbf5b2faa5680'; // ghs main (origin/main is its parent)
const sha = (c) => c.repeat(40);

const json = (res, status, body, headers = {}) => {
  res.writeHead(status, { 'content-type': 'application/json; charset=utf-8', ...headers });
  res.end(body === undefined ? '' : JSON.stringify(body));
};
const notFound = (res) => json(res, 404, { message: 'Not Found', documentation_url: 'https://docs.github.com/rest' });

// ------------------------------------------------------------------ REST

// Writes to pull request 99 (or with "echo" in their body) are refused with an answer that repeats the
// request exactly (keys sorted), so a recording shows what was sent, not only that it succeeded.
const canon = (v) => (Array.isArray(v) ? `[${v.map(canon).join(',')}]` : v && typeof v === 'object' ? `{${Object.keys(v).sort().map((k) => `${JSON.stringify(k)}:${canon(v[k])}`).join(',')}}` : JSON.stringify(v));
const echo = (res, req, url, raw) => {
  let body = '';
  try {
    body = raw ? canon(JSON.parse(raw)) : '(none)';
  } catch {
    body = `(not JSON) ${raw}`;
  }
  return json(res, 422, { message: `echo ${req.method} ${url.pathname.replace(/^\/api\/v3/, '')}${url.search} ${body}` });
};

// A ZIP archive (deflate) of the given files, like a run's log archive.
function zip(files) {
  const crcTable = Array.from({ length: 256 }, (_, n) => {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    return c >>> 0;
  });
  const crc32 = (b) => {
    let c = 0xffffffff;
    for (const x of b) c = crcTable[(c ^ x) & 0xff] ^ (c >>> 8);
    return (c ^ 0xffffffff) >>> 0;
  };
  const locals = [];
  const central = [];
  let offset = 0;
  for (const [name, text] of files) {
    const data = Buffer.from(text, 'utf8');
    const packed = zlib.deflateRawSync(data);
    const nameBuf = Buffer.from(name, 'utf8');
    const loc = Buffer.alloc(30);
    loc.writeUInt32LE(0x04034b50, 0);
    loc.writeUInt16LE(20, 4);
    loc.writeUInt16LE(0x800, 6);
    loc.writeUInt16LE(8, 8);
    loc.writeUInt32LE(crc32(data), 14);
    loc.writeUInt32LE(packed.length, 18);
    loc.writeUInt32LE(data.length, 22);
    loc.writeUInt16LE(nameBuf.length, 26);
    const cen = Buffer.alloc(46);
    cen.writeUInt32LE(0x02014b50, 0);
    cen.writeUInt16LE(20, 4);
    cen.writeUInt16LE(20, 6);
    cen.writeUInt16LE(0x800, 8);
    cen.writeUInt16LE(8, 10);
    cen.writeUInt32LE(crc32(data), 16);
    cen.writeUInt32LE(packed.length, 20);
    cen.writeUInt32LE(data.length, 24);
    cen.writeUInt16LE(nameBuf.length, 28);
    cen.writeUInt32LE(offset, 42);
    locals.push(loc, nameBuf, packed);
    central.push(cen, nameBuf);
    offset += 30 + nameBuf.length + packed.length;
  }
  const cenBuf = Buffer.concat(central);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(files.length, 8);
  end.writeUInt16LE(files.length, 10);
  end.writeUInt32LE(cenBuf.length, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...locals, cenBuf, end]);
}

const RUN_ZIP = zip([
  ['build/', ''],
  ['build/2_Run tests.txt', 'testing\nFAIL one'],
  ['build/1_Set up job.txt', 'setting up'],
  ['build/notes.md', 'no step number'],
  ['Lint Code/1_Lint.txt', 'lint ok'],
  ['0_deploy.txt', 'deploying all'],
]);
const BLOBS = {
  '/blob/job1.txt': ['text/plain', Buffer.from('line 1\nline 2\n##[error]Process completed with exit code 1.\n')],
  '/blob/run7.zip': ['application/zip', RUN_ZIP],
};

const b64 = (t) => Buffer.from(t, 'utf8').toString('base64').replace(/(.{60})/g, '$1\n');
const WORKFLOW_FILES = {
  '.github/workflows/ci.yml': `name: CI
on:
  push:
  workflow_dispatch:
    inputs:
      level:
        description: 'Log level' # shown in the form
        required: true
        default: "warning"
        type: choice
        options:
          - info
          - warning
      tags:
        description: Test tags
        type: boolean
      envs:
        type: environment
        options: [ staging, 'prod' ]

jobs:
  build:
    runs-on: ubuntu-latest
    env:
      TOKEN: \${{ secrets.NPM_TOKEN }}
      SELF: \${{ secrets.GITHUB_TOKEN }}
      DEPLOY: \${{ secrets.Deploy_Key }}
`,
  '.github/workflows/labels.yml': `name: Labels
on:
  pull_request:
    types: [opened, labeled, unlabeled]
jobs:
  gate:
    if: contains(github.event.pull_request.labels.*.name, 'safe to test') && !contains(github.event.pull_request.labels.*.name, 'do not merge')
    runs-on: ubuntu-latest
    steps:
      - uses: mheap/github-action-required-labels@v5
        with:
          mode: exactly
          count: 1
          labels: |
            semver:patch, semver:minor
            "semver:major"
      - run: echo \${{ github.event.label.name == 'deploy' }} \${{ secrets.npm_token }}
      - uses: actions/github-script@v7
        with:
          script: |
            const ok = context.payload.pull_request.labels.some(l => l.name === 'approved');
            if (labels.includes('blocked')) core.setFailed('no');
`,
  '.github/workflows/dispatch.yml': `on: [push, workflow_dispatch]
jobs: {}
`,
  '.github/dependabot.yml': `version: 2
updates: []
`,
};


const patch = (lines) => lines.join('\n');
const FILES = [
  { filename: 'src/app.ts', status: 'modified', additions: 2, deletions: 1, changes: 3, patch: patch(['@@ -1,3 +1,4 @@', ' import x;', '-old();', '+fresh();', '+more();', ' end;']) },
  { filename: 'docs/new.md', status: 'added', additions: 2, deletions: 0, changes: 2, patch: patch(['@@ -0,0 +1,2 @@', '+# New', '+text']) },
  { filename: 'old.txt', status: 'removed', additions: 0, deletions: 1, changes: 1, patch: patch(['@@ -1 +0,0 @@', '-gone']) },
  { filename: 'lib/moved.ts', previous_filename: 'lib/orig.ts', status: 'renamed', additions: 0, deletions: 0, changes: 0 },
  { filename: 'logo.png', status: 'modified', additions: 0, deletions: 0, changes: 0 },
  { filename: 'data/huge.json', status: 'modified', additions: 9000, deletions: 10, changes: 9010 },
];

const user = (login, type = 'User') => ({ login, avatar_url: `https://avatars.example/${login}`, type });
const REST_PULLS = [
  { id: 501, node_id: 'PR_r1', number: 1, title: 'Add the feature', state: 'open', draft: false, merged_at: null, user: user('standin'), assignees: [user('helper')], requested_reviewers: [user('helper')], labels: [{ name: 'bug', color: 'd73a4a', description: 'Broken' }, { name: 'docs' }], milestone: { title: 'v1.0' }, created_at: '2024-05-01T00:00:00Z', updated_at: '2024-05-02T00:00:00Z', base: { ref: 'main' }, head: { ref: 'feature' } },
  { id: 502, number: 2, title: 'Fix the docs', state: 'closed', draft: true, merged_at: null, user: user('bot', 'Bot'), assignees: [], labels: [], milestone: null, created_at: '2024-04-01T00:00:00Z', updated_at: '2024-04-02T00:00:00Z', base: { ref: 'main' }, head: { ref: 'docs' } },
  { id: 503, node_id: 'PR_r3', number: 3, title: 'Merge me', state: 'closed', draft: false, merged_at: '2024-03-03T00:00:00Z', user: null, created_at: '2024-03-01T00:00:00Z', updated_at: '2024-03-03T00:00:00Z', base: { ref: 'main' }, head: { ref: 'merge-me' } },
];

function write(req, res, url, rest, raw) {
  const blobUrl = (p) => `https://127.0.0.1:${STANDIN.port}${p}`;
  if (/(^|\/)99(\/|$)/.test(rest) || /echo/.test(raw) || /echo/.test(rest)) return echo(res, req, url, raw);
  let body = {};
  try {
    body = raw ? JSON.parse(raw) : {};
  } catch {
    /* empty */
  }
  if (rest === '/pulls' && req.method === 'POST') {
    if (body.head === 'exists') return json(res, 422, { message: 'Validation Failed', errors: [{ message: `A pull request already exists for ${OWNER}:exists.` }] });
    if (body.head === 'island') return json(res, 422, { message: 'Validation Failed', errors: [{ message: 'The island branch has no history in common with main' }] });
    if (body.head === 'same') return json(res, 422, { message: 'Validation Failed', errors: [{ message: 'No commits between main and same' }] });
    if (body.head === 'ghost') return json(res, 422, { message: 'Validation Failed', errors: [{ message: 'head sha is invalid' }] });
    if (body.head === 'gone') return notFound(res);
    if (body.head && String(body.head).startsWith('git-baba/')) return json(res, 201, { number: 31, node_id: 'PR_31', html_url: `https://github.com/${OWNER}/${NAME}/pull/31` });
    return json(res, 201, { number: 12, node_id: 'PR_12', html_url: `https://github.com/${OWNER}/${NAME}/pull/12` });
  }
  if (/^\/pulls\/\d+\/reviews$/.test(rest)) {
    if (rest.startsWith('/pulls/98/')) return json(res, 422, { message: 'Unprocessable Entity', errors: ['Can not approve your own pull request'] });
    return json(res, 200, { id: 77, state: body.event === 'APPROVE' ? 'APPROVED' : 'COMMENTED', html_url: `https://github.com/${OWNER}/${NAME}/pull/1#pullrequestreview-77` });
  }
  if (/^\/pulls\/\d+\/requested_reviewers$/.test(rest) && (body.reviewers ?? []).includes('nobody')) return json(res, 422, { message: 'Reviews may only be requested from collaborators. One or more of the users or teams you specified is not a collaborator of the standco/widgets repository.' });
  if (/^\/issues\/\d+\/assignees$/.test(rest) && (body.assignees ?? []).includes('nobody')) return json(res, 403, { message: 'Must have admin rights to Repository.' });
  if (/^\/issues\/\d+\/labels$/.test(rest) && (body.labels ?? []).includes('nope')) return json(res, 404, { message: 'Label does not exist' });
  if (rest === '/labels' && body.name === 'bug') return json(res, 422, { message: 'Validation Failed', errors: [{ resource: 'Label', code: 'already_exists', field: 'name' }] });
  if (/^\/actions\/runs\/\d+\/(rerun|rerun-failed-jobs|cancel)$/.test(rest) && rest.includes('/13/')) return json(res, 409, { message: 'Cannot cancel a workflow run that is completed.' });
  if (rest === '/git/refs') return json(res, 201, { ref: body.ref, object: { sha: body.sha } });
  if (/^\/contents\//.test(rest) && req.method === 'PUT') return json(res, 200, { content: { path: rest.slice(10) }, commit: { sha: sha('9'), html_url: `https://github.com/${OWNER}/${NAME}/commit/${sha('9')}` } });
  void blobUrl;
  return json(res, req.method === 'POST' ? 201 : 200, {});
}

function actions(req, res, url, rest) {
  const blobUrl = (p) => `https://127.0.0.1:${STANDIN.port}${p}`;
  const page = Number(url.searchParams.get('page') ?? '1');
  const run = (id, extra = {}) => ({ id, name: id === 101 ? 'CI' : null, workflow_id: id === 103 ? 2 : 1, run_number: id - 100, run_attempt: id === 102 ? 2 : undefined, event: 'push', head_branch: id === 103 ? null : 'main', head_sha: HEAD, status: id === 102 ? 'in_progress' : 'completed', conclusion: id === 101 ? 'failure' : id === 103 ? 'success' : null, created_at: '2024-05-01T10:00:00Z', run_started_at: id === 103 ? null : '2024-05-01T10:01:00Z', updated_at: '2024-05-01T10:06:30Z', actor: id === 103 ? null : { login: 'standin' }, display_title: id === 101 ? 'Fix the build' : undefined, head_commit: id === 102 ? { message: 'Second line\nmore' } : null, html_url: `https://github.com/${OWNER}/${NAME}/actions/runs/${id}`, ...extra });
  if (rest === '/actions/workflows') {
    const all = [
      { id: 1, name: 'CI', path: '.github/workflows/ci.yml', state: 'active', html_url: 'https://github.com/w/1' },
      { id: 2, name: 'Labels', path: '.github/workflows/labels.yml', state: 'active', html_url: 'https://github.com/w/2' },
      { id: 3, name: 'Old', path: '.github/workflows/old.yml', state: 'disabled_manually', html_url: 'https://github.com/w/3' },
      { id: 4, name: 'Dispatch', path: '.github/workflows/dispatch.yml', state: 'active', html_url: 'https://github.com/w/4' },
      { id: 5, name: 'Pages', path: 'dynamic/pages/pages-build-deployment', state: 'active', html_url: 'https://github.com/w/5' },
      { id: 6, name: 'Missing', path: '.github/workflows/missing.yml', state: 'active', html_url: 'https://github.com/w/6' },
    ];
    const next = { link: `<https://127.0.0.1:${STANDIN.port}/api/v3/repos/${OWNER}/${NAME}/actions/workflows?per_page=100&page=2>; rel="next"` };
    return page === 1 ? json(res, 200, { total_count: 6, workflows: all.slice(0, 3) }, next) : json(res, 200, { total_count: 6, workflows: all.slice(3) });
  }
  let m = /^\/actions\/(?:workflows\/(\d+)\/)?runs$/.exec(rest);
  if (m && url.searchParams.get('event') === 'workflow_dispatch') {
    // A dispatch on main starts a run at once; elsewhere none shows up.
    return json(res, 200, { total_count: 1, workflow_runs: url.searchParams.get('branch') === 'main' ? [{ id: 777, created_at: new Date().toISOString() }] : [] });
  }
  if (m) {
    if (m[1] === '404') return notFound(res);
    // The first run's name repeats the query, so the recording shows what was asked.
    return json(res, 200, { total_count: m[1] ? 31 : 45, workflow_runs: [run(101, { name: `CI ${url.search}` }), run(102), run(103)] });
  }
  m = /^\/actions\/runs\/(\d+)$/.exec(rest);
  if (m) return m[1] === '404' ? notFound(res) : json(res, 200, run(Number(m[1]) > 103 ? 101 : Number(m[1])));
  m = /^\/actions\/runs\/(\d+)\/jobs$/.exec(rest);
  if (m)
    return json(res, 200, {
      total_count: 2,
      jobs: [
        { id: 201, name: 'build', status: 'completed', conclusion: 'failure', started_at: '2024-05-01T10:01:00Z', completed_at: '2024-05-01T10:05:00Z', runner_name: 'GitHub Actions 2', labels: ['ubuntu-latest', 7], html_url: 'https://github.com/j/201', steps: [{ name: 'Set up job', status: 'completed', conclusion: 'success', number: 1, started_at: '2024-05-01T10:01:00Z', completed_at: '2024-05-01T10:01:05Z' }, { name: 'Run tests', status: 'completed', conclusion: 'failure', number: 2 }] },
        { id: 202, name: 'lint', status: 'queued', conclusion: null, labels: 'self-hosted' },
      ],
    });
  m = /^\/actions\/jobs\/(\d+)\/logs$/.exec(rest);
  if (m) {
    const id = Number(m[1]);
    if (id === 1) return json(res, 302, undefined, { location: blobUrl('/blob/job1.txt') });
    if (id === 2) {
      res.writeHead(200, { 'content-type': 'text/plain' });
      return res.end('direct log text\n');
    }
    if (id === 3) {
      res.writeHead(200, { 'content-type': 'text/plain' });
      return res.end('  \n');
    }
    if (id === 5) return json(res, 302, undefined, { location: 'http://insecure.example/log.txt' });
    if (id === 6) return json(res, 302, undefined, { location: blobUrl('/blob/expired.txt') });
    return notFound(res);
  }
  m = /^\/actions\/runs\/(\d+)\/logs$/.exec(rest);
  if (m) {
    const id = Number(m[1]);
    if (id === 7) return json(res, 302, undefined, { location: blobUrl('/blob/run7.zip') });
    if (id === 8) return json(res, 302, undefined, { location: blobUrl('/blob/expired.zip') });
    if (id === 9) {
      res.writeHead(200, { 'content-type': 'application/zip' });
      return res.end('not a zip at all, but long enough to look for the end record');
    }
    return json(res, 410, { message: 'Logs have expired' });
  }
  m = /^\/check-runs\/(\d+)\/annotations$/.exec(rest);
  if (m)
    return json(res, 200, [
      { annotation_level: 'failure', title: 'Test failed', message: 'expected 1, got 2', path: 'src/app.test.ts', start_line: 12 },
      { annotation_level: 'warning', title: '', message: null, path: '.github', start_line: null },
      { annotation_level: 'notice', message: 7 },
    ]);
  return null;
}

const ALERT = (n, extra = {}) => ({
  number: n,
  state: 'open',
  rule: { id: 'js/sql-injection', name: 'SQL injection', description: 'Short', full_description: 'Database query built from user-controlled sources', security_severity_level: 'high', severity: 'error', tags: ['security', 'external/cwe/cwe-089'], help: '# Fix it\nUse parameters.' },
  tool: { name: 'CodeQL', version: '2.17.0' },
  most_recent_instance: { ref: 'refs/heads/main', message: { text: 'This query depends on a user-provided value.' }, location: { path: 'src/db.ts', start_line: 10, end_line: 12 } },
  created_at: '2024-05-01T10:00:00Z',
  updated_at: '2024-05-02T10:00:00Z',
  dismissed_reason: null,
  html_url: `https://github.com/${OWNER}/${NAME}/security/code-scanning/${n}`,
  ...extra,
});
const DEP = (n, extra = {}) => ({
  number: n,
  state: 'open',
  dependency: { package: { ecosystem: 'npm', name: 'lodash' }, manifest_path: 'package-lock.json', scope: 'runtime' },
  security_advisory: { ghsa_id: 'GHSA-xxxx-yyyy-zzzz', cve_id: 'CVE-2021-23337', summary: 'Command injection', description: 'Long text', severity: 'high', cvss: { score: 7.2 }, references: [{ url: 'https://nvd.example/1' }, { url: '' }, {}] },
  security_vulnerability: { package: { ecosystem: 'npm', name: 'lodash' }, severity: 'high', vulnerable_version_range: '< 4.17.21', first_patched_version: { identifier: '4.17.21' } },
  created_at: '2024-05-01T10:00:00Z',
  updated_at: '2024-05-03T10:00:00Z',
  dismissed_reason: null,
  html_url: `https://github.com/${OWNER}/${NAME}/security/dependabot/${n}`,
  ...extra,
});

function security(req, res, url, rest, next) {
  const page = Number(url.searchParams.get('page') ?? '1');
  if (rest === '/vulnerability-alerts') return json(res, 204);
  if (rest === '/automated-security-fixes') return json(res, 200, { enabled: true, paused: false });
  if (rest === '/code-scanning/default-setup') return json(res, 200, { state: 'not-configured', languages: [] });
  // The tool or ecosystem filter picks how GitHub refuses: off = not enabled, secret = no access, nope = missing.
  const refusal = (v) =>
    v === 'off'
      ? json(res, 403, { message: 'Advanced Security must be enabled for this repository to use code scanning.' })
      : v === 'secret'
        ? json(res, 403, { message: 'Resource not accessible by integration' })
        : v === 'nope'
          ? notFound(res)
          : v === 'boom'
            ? json(res, 500, { message: 'Server Error' })
            : null;
  if (rest === '/code-scanning/alerts') {
    const r = refusal(url.searchParams.get('tool_name'));
    if (r !== null) return r;
    // The first alert's message repeats the query, so the recording shows what was asked.
    if (page === 1) return json(res, 200, [ALERT(1, { most_recent_instance: { ref: 'refs/heads/main', message: { text: `query ${url.search}` }, location: { path: 'src/db.ts', start_line: 10 } } }), ALERT(2, { rule: { id: 'js/unused-local-variable', tags: ['maintainability'], severity: 'note', description: 'Unused variable' }, most_recent_instance: null, tool: null, updated_at: undefined })], next(2));
    return json(res, 200, [ALERT(3, { state: 'dismissed', dismissed_reason: 'false positive', rule: { name: 'No id', tags: ['Style'], security_severity_level: 'low' } })]);
  }
  let m = /^\/code-scanning\/alerts\/(\d+)$/.exec(rest);
  if (m) return m[1] === '404' ? notFound(res) : json(res, 200, m[1] === '2' ? { number: 2, state: 'fixed', rule: null } : ALERT(Number(m[1])));
  m = /^\/code-scanning\/alerts\/(\d+)\/instances$/.exec(rest);
  if (m) {
    if (m[1] !== '1') return notFound(res);
    return json(res, 200, [{ ref: 'refs/heads/main', state: 'open', location: { path: 'src/db.ts', start_line: 10 }, commit_sha: sha('c') }, { ref: 'refs/pull/1/merge', state: 'fixed', location: null }]);
  }
  if (rest === '/dependabot/alerts') {
    const r = refusal(url.searchParams.get('ecosystem'));
    if (r !== null) return r;
    if (url.searchParams.get('ecosystem') === 'disabled') return json(res, 403, { message: 'Dependabot alerts are disabled for this repository.' });
    if (page === 1) return json(res, 200, [DEP(1, { dependency: { package: { ecosystem: 'npm', name: `query ${url.search}` }, manifest_path: 'package-lock.json' } }), DEP(2, { security_advisory: { ghsa_id: 'GHSA-2', cvss: { score: null }, cvss_severities: { cvss_v4: { score: 9.1 } } }, security_vulnerability: null, dependency: null, updated_at: null })], next(2));
    return json(res, 200, [DEP(3, { state: 'dismissed', dismissed_reason: 'tolerable_risk', security_advisory: null })]);
  }
  if (rest === '/contributors') {
    if (url.searchParams.get('anon') === 'true') return json(res, 200, [{ login: 'standin', contributions: 40 }], { link: `<https://127.0.0.1:${STANDIN.port}/api/v3/repos/${OWNER}/${NAME}/contributors?per_page=1&anon=true&page=2>; rel="next", <https://127.0.0.1:${STANDIN.port}/api/v3/repos/${OWNER}/${NAME}/contributors?per_page=1&anon=true&page=17>; rel="last"` });
    return json(res, 200, [{ login: 'standin', avatar_url: 'https://avatars.example/standin', contributions: 40, html_url: 'https://github.com/standin' }, { login: 'helper', contributions: 2 }, { contributions: 7, type: 'Anonymous' }]);
  }
  if (rest === '/deployments')
    return json(res, 200, [
      { id: 501, environment: 'production', ref: 'main', sha: sha('d'), created_at: '2024-05-01T10:00:00Z', creator: { login: 'standin' } },
      { id: 502, environment: 'preview', ref: 'feature', sha: sha('e'), created_at: '2024-05-02T10:00:00Z', creator: null },
      { id: 503, environment: 'staging', ref: 'main', sha: sha('f'), created_at: '2024-05-03T10:00:00Z' },
    ]);
  m = /^\/deployments\/(\d+)\/statuses$/.exec(rest);
  if (m) {
    if (m[1] === '501') return json(res, 200, [{ state: 'success', environment_url: '', target_url: 'https://deploy.example/501' }]);
    if (m[1] === '502') return json(res, 200, []);
    return notFound(res);
  }
  if (rest === '/environments')
    return json(res, 200, { total_count: 4, environments: [{ name: 'production', protection_rules: [{ type: 'required_reviewers' }] }, { name: 'staging', protection_rules: [] }, { name: 'copilot' }, { name: 'broken env' }] });
  if (rest === '/actions/secrets') return json(res, 200, { total_count: 2, secrets: [{ name: 'NPM_TOKEN', created_at: '2024-01-01T00:00:00Z', updated_at: '2024-02-01T00:00:00Z' }, { name: 'UNUSED' }] });
  if (rest === '/environments/production/secrets') return json(res, 200, { total_count: 1, secrets: [{ name: 'DEPLOY_KEY', created_at: '2024-01-01T00:00:00Z' }] });
  if (rest === '/environments/staging/secrets') return json(res, 200, { total_count: 0, secrets: [] });
  if (rest === '/environments/copilot/secrets') return json(res, 200, { total_count: 1, secrets: [{ name: 'COPILOT_MCP_KEY' }] });
  if (rest === '/environments/broken%20env/secrets') return json(res, 403, { message: 'Must have admin rights to Repository.' });
  if (rest === '/actions/organization-secrets') return json(res, 200, { total_count: 1, secrets: [{ name: 'ORG_ONE', visibility: 'selected', updated_at: '2024-03-01T00:00:00Z' }] });
  if (rest === '/keys')
    return json(res, 200, [
      { id: 31, title: 'CI', key: 'ssh-ed25519 AAAAdeploy', read_only: true, verified: true, created_at: '2024-01-01T00:00:00Z', last_used: '2024-05-01T00:00:00Z', added_by: 'standin' },
      { id: 32, key: 'ssh-rsa AAAAwrite' },
    ]);
  if (rest === '/branches') return json(res, 200, [{ name: 'main', commit: { sha: HEAD }, protected: true }, { name: 'feature', commit: { sha: sha('f') } }, { name: 'gone' }]);
  if (rest === '/commits') {
    const ref = url.searchParams.get('sha');
    if (ref === 'nowhere') return json(res, 404, { message: 'No commit found for SHA: nowhere' });
    const one = (i) => ({ sha: sha(String(i % 10)), commit: { message: `Commit ${i}\n\nbody`, author: { name: 'Stand In', date: '2024-05-01T00:00:00Z' }, verification: { verified: i % 2 === 0 } }, author: i % 3 === 0 ? null : { login: 'standin', avatar_url: 'https://avatars.example/standin' }, html_url: `https://github.com/c/${i}` });
    if (ref === 'main' && page === 1) return json(res, 200, Array.from({ length: 40 }, (_, i) => one(i)));
    return json(res, 200, [one(40), { sha: sha('9'), commit: null, html_url: 'https://github.com/c/x' }]);
  }
  if (rest === '/releases')
    return json(res, 200, [
      { name: '', tag_name: 'v2.0.0', published_at: '2024-05-01T10:00:00Z', html_url: 'https://github.com/r/2', prerelease: false, draft: false },
      { name: 'Draft', tag_name: 'v3.0.0', published_at: null, html_url: 'https://github.com/r/3', prerelease: false, draft: true },
      { name: 'Beta', tag_name: 'v2.1.0-beta', published_at: null, html_url: 'https://github.com/r/21', prerelease: true, draft: false },
    ]);
  return null;
}

// The account's own repositories, for creating and cloning (src-tauri/tests/repo_flows.rs). Their files are
// on the Git stand-in at GIT_BASE. A name that starts with "have-" exists; any other can be created.
const GIT_BASE = require.main === module ? process.argv[3] : undefined;
function accountRepo(req, res, p, raw) {
  const about = (name, isPrivate) => ({
    id: 70, name, full_name: `${STANDIN.login}/${name}`, private: isPrivate, default_branch: 'main', owner: { login: STANDIN.login, type: 'User' },
    html_url: `https://github.com/${STANDIN.login}/${name}`, clone_url: `${GIT_BASE}/${STANDIN.login}/${name}.git`, ssh_url: `git@github.com:${STANDIN.login}/${name}.git`,
    permissions: { admin: true, push: true, pull: true },
  });
  if (p === '/user/repos' && req.method === 'POST') {
    const body = JSON.parse(raw);
    return json(res, 201, about(body.name, body.private));
  }
  const m = new RegExp(`^/repos/${STANDIN.login}/(have-[^/]+)$`).exec(p);
  return m && req.method === 'GET' ? json(res, 200, about(m[1], true)) : null;
}

function rest(req, res, url, raw) {
  const p = url.pathname.replace(/^\/api\/v3/, '');
  if (p === '/user') return json(res, 200, { login: STANDIN.login, name: 'Stand In', id: 1 }, { 'x-oauth-scopes': 'repo, workflow' });
  if (p === '/user/orgs') return json(res, 200, []);
  // The repositories the clone dialog lists (one page).
  if (p === '/user/repos' && req.method === 'GET')
    return json(res, 200, [
      { full_name: 'standco/widgets', owner: { login: 'standco' }, name: 'widgets', private: true, fork: false, archived: false, description: 'Widgets', pushed_at: '2024-05-01T00:00:00Z' },
      { full_name: 'standin/notes', owner: { login: 'standin' }, name: 'notes', private: false, fork: true, archived: true, description: null, updated_at: '2024-04-01T00:00:00Z' },
    ]);
  if (GIT_BASE) {
    const made = accountRepo(req, res, p, raw);
    if (made !== null) return made;
  }
  if (p === '/user' && req.method === 'PATCH') return /echo/.test(raw) ? echo(res, req, url, raw) : json(res, 200, { login: STANDIN.login });
  if (p === '/user/emails') return json(res, 200, [{ email: 'standin@example.com', verified: true, primary: true }, { email: 'old@example.com', verified: 0 }, { email: 'noreply@example.com' }]);
  if (p === '/user/keys' && req.method === 'GET')
    return json(res, 200, [
      { id: 11, title: 'Laptop', key: 'ssh-ed25519 AAAAone', created_at: '2024-01-01T00:00:00Z', verified: true, read_only: false },
      { id: 12, title: null, key: 'ssh-rsa AAAAtwo' },
    ]);
  if (p === '/user/ssh_signing_keys' && req.method === 'GET') return json(res, 403, { message: 'Resource not accessible by personal access token' }, { 'x-accepted-github-permissions': 'ssh_signing_keys=read' });
  if (p === '/user/gpg_keys' && req.method === 'GET')
    return json(res, 200, [
      { id: 21, key_id: 'ABCDEF0123456789', emails: [{ email: 'standin@example.com', verified: true }, { email: 'x@example.com' }], created_at: '2024-01-01T00:00:00Z', expires_at: null, can_sign: true, revoked: false, subkeys: [{}, {}] },
      { id: 22, key_id: '1111222233334444', revoked: true },
    ]);
  if (p.startsWith(`/orgs/${OWNER}/actions/secrets`)) {
    if (req.method === 'DELETE') return /ECHO/.test(p) ? echo(res, req, url, raw) : json(res, 204);
    return json(res, 200, { total_count: 4, secrets: [{ name: 'ORG_ONE' }] });
  }
  if (p === '/installation/token' && req.method === 'DELETE') return json(res, 204);
  const inst = /^\/app\/installations\/(\d+)\/access_tokens$/.exec(p);
  if (inst && req.method === 'POST') {
    let body = {};
    try {
      body = JSON.parse(raw);
    } catch {
      /* empty */
    }
    if (inst[1] !== String(APP.installationId)) return notFound(res);
    if (body.permissions && body.permissions.organization_secrets) return json(res, 422, { message: 'The permissions requested are not granted to this installation.' });
    // A push's token that may change workflow files: not granted at first, then the App has the permission.
    const wide = !!body.permissions?.workflows && body.permissions.contents === 'write';
    if (wide && !workflowsAsked) {
      workflowsAsked = true;
      return json(res, 422, { message: 'The permissions requested are not granted to this installation.' });
    }
    return json(res, 201, { token: wide ? WORKFLOW_TOKEN : INSTALL_TOKEN, expires_at: '2099-01-01T00:00:00Z', permissions: { metadata: 'read', ...(body.permissions ?? {}) }, repositories: (body.repositories ?? []).map((r) => ({ full_name: `${OWNER}/${r}` })) });
  }
  const userKey = /^\/user\/(keys|ssh_signing_keys|gpg_keys)(?:\/(\d+))?$/.exec(p);
  if (userKey && req.method !== 'GET') {
    if (userKey[1] === 'ssh_signing_keys') return json(res, 403, { message: 'Resource not accessible by personal access token' }, { 'x-accepted-github-permissions': 'ssh_signing_keys=write' });
    if (userKey[2] === '404') return notFound(res);
    if (userKey[2] === '403') return json(res, 403, { message: 'Resource not accessible by integration' });
    if (/echo/.test(raw) || userKey[2] === '99') return echo(res, req, url, raw);
    if (/BAD KEY/.test(raw)) return json(res, 422, { message: 'Validation Failed', errors: [{ resource: 'GpgKey', code: 'custom', message: 'We got an error doing that.' }] });
    return json(res, req.method === 'POST' ? 201 : 204, req.method === 'POST' ? { id: 50 } : undefined);
  }
  if (p === `/user/starred/${OWNER}/${NAME}`) return json(res, 204);
  if (p === `/user/starred/${OWNER}/locked`) return notFound(res);
  if (p === '/search/issues') {
    const q = url.searchParams.get('q') ?? '';
    if (!q.includes(`repo:${OWNER}/${NAME} `)) return json(res, 200, { total_count: 0, items: [] });
    return json(res, 200, {
      total_count: 3,
      items: [
        { number: 21, title: `Bump lodash from 4.17.20 to 4.17.21 (${url.search})`, state: 'open', html_url: 'https://github.com/i/21', pull_request: { merged_at: null } },
        { number: 22, title: 'build(deps): bump Actions/Checkout from 3 to 4', state: 'closed', html_url: 'https://github.com/i/22', pull_request: { merged_at: '2024-05-01T10:00:00Z' } },
        { number: 23, title: 'Update the docs', state: 'closed', html_url: 'https://github.com/i/23' },
      ],
    });
  }
  const m = /^\/repos\/([^/]+)\/([^/]+)(\/.*)?$/.exec(p);
  if (!m || m[1] !== OWNER || (m[2] !== NAME && m[2] !== 'locked')) return notFound(res);
  const rest = m[3] ?? '';
  if (rest === '/installation') return m[2] === NAME ? json(res, 200, { id: APP.installationId, account: { login: OWNER }, target_type: 'Organization', repository_selection: 'selected', permissions: { contents: 'write', metadata: 'read', pull_requests: 'write' } }) : notFound(res);
  if (m[2] === NAME) {
    const mr = mergeRoutes(req, res, rest, raw);
    if (mr !== null) return mr;
  }
  if (req.method !== 'GET') return write(req, res, url, rest, raw);
  if (rest === '' && req.method === 'GET') {
    const about = { id: 7, name: m[2], full_name: `${OWNER}/${m[2]}`, private: true, default_branch: 'main', html_url: `https://github.com/${OWNER}/${m[2]}` };
    // The widgets repository has everything the About sidebar and security page show; locked is bare.
    if (m[2] === 'locked') return json(res, 200, { ...about, license: null, homepage: null, owner: { login: OWNER, type: 'User' }, permissions: { admin: false, maintain: false, push: false, triage: true, pull: true } });
    return json(res, 200, {
      ...about,
      description: 'Widgets for everyone',
      homepage: '',
      topics: ['ui', 'widgets'],
      license: { spdx_id: 'NOASSERTION', name: 'Custom licence' },
      fork: true,
      parent: { full_name: 'upstream/widgets' },
      stargazers_count: 5,
      forks_count: 2,
      watchers_count: 9,
      open_issues_count: 3,
      owner: { login: OWNER, type: 'Organization' },
      security_and_analysis: { secret_scanning: { status: 'enabled' }, advanced_security: { status: 'disabled' } },
    });
  }
  if (rest === '/pulls') {
    const head = url.searchParams.get('head');
    if (head !== null) return json(res, 200, head === `${OWNER}:feature` && url.searchParams.get('base') === 'main' ? [{ number: 1, title: 'Add the feature', html_url: `https://github.com/${OWNER}/${NAME}/pull/1` }] : []);
    return json(res, 200, REST_PULLS);
  }
  if (m[2] === 'locked') return notFound(res);
  const page = Number(url.searchParams.get('page') ?? '1');
  const next = (n) => ({ link: `<https://127.0.0.1:${STANDIN.port}/api/v3/repos/${OWNER}/${NAME}${rest}?per_page=100&page=${n}>; rel="next"` });

  let pr = /^\/pulls\/(\d+)$/.exec(rest);
  if (pr) {
    const n = Number(pr[1]);
    if (n === 9) return notFound(res);
    return json(res, 200, { number: n, head: { sha: sha(String(n % 10)) } });
  }
  pr = /^\/pulls\/(\d+)\/files$/.exec(rest);
  if (pr) {
    const n = Number(pr[1]);
    if (n === 1) return page === 1 ? json(res, 200, FILES.slice(0, 2), next(2)) : json(res, 200, FILES.slice(2));
    if (n === 4) return json(res, 500, { message: 'Server Error' });
    if (n === 5)
      return json(res, 403, { message: 'Resource not accessible by personal access token' }, { 'x-accepted-github-permissions': 'pull_requests=read; contents=read' });
    if (n === 6) return json(res, 502, { message: 'Bad Gateway' });
    if (n === 10) return json(res, 429, { message: 'API rate limit exceeded' });
    return json(res, 200, []);
  }
  const a = actions(req, res, url, rest);
  if (a !== null) return a;
  const sc = security(req, res, url, rest, next);
  if (sc !== null) return sc;
  if (rest === '/languages') return json(res, 200, { TypeScript: 900, Python: 50, JavaScript: 40, Shell: 3 });
  if (rest === '/contents') return json(res, 200, [{ name: 'package.json', type: 'file' }, { name: 'requirements-dev.txt', type: 'file' }, { name: 'App.csproj', type: 'file' }, { name: '.github', type: 'dir' }, { name: 'Dockerfile.prod', type: 'file' }]);
  const file = /^\/contents\/(.+)$/.exec(rest);
  if (file) {
    const p = file[1].split('/').map(decodeURIComponent).join('/');
    if (p === '.github/workflows') return json(res, 200, [{ name: 'ci.yml', type: 'file' }]);
    if (p === '.github/workflows/broken.yml') return json(res, 200, { type: 'symlink', target: 'x' });
    const text = WORKFLOW_FILES[p];
    if (text === undefined) return notFound(res);
    return json(res, 200, { type: 'file', path: p, sha: sha(p.length % 10 === 0 ? 'a' : String(p.length % 10)), content: b64(text), encoding: 'base64' });
  }
  if (rest === '/git/ref/heads/main') return json(res, 200, { ref: 'refs/heads/main', object: { sha: HEAD } });
  if (rest === '/labels') return json(res, 200, [{ id: 1, name: 'bug', color: 'd73a4a', description: "Something isn't working" }, { id: 2, name: 'docs', color: '0075ca', description: null }]);
  if (rest === '/milestones') return json(res, 200, [{ number: 1, title: 'v1.0', state: 'open', due_on: '2025-01-01T08:00:00Z' }]);
  if (rest === '/assignees') return json(res, 200, [{ login: 'standin', avatar_url: 'https://avatars.example/u/1' }, { login: 'helper', avatar_url: 'https://avatars.example/u/2' }]);
  if (rest === '/tags')
    return page === 1
      ? json(res, 200, [{ name: 'v1.1', commit: { sha: sha('a') } }, { name: 'broken' }], next(2))
      : json(res, 200, [{ name: 'v1.0', commit: { sha: sha('b') } }]);
  if (rest === '/branches/main') return json(res, 200, { name: 'main', commit: { sha: HEAD } });
  if (rest === '/branches/nowhere') return json(res, 200, { name: 'nowhere', commit: { sha: HEAD } });
  if (rest === '/branches/feature') return json(res, 200, { name: 'feature', commit: { sha: sha('f') } });
  if (rest === '/branches/island') return json(res, 200, { name: 'island', commit: { sha: sha('e') } });
  const cmp = /^\/compare\/([0-9a-f]{40})\.\.\.([0-9a-f]{40})$/.exec(rest);
  if (cmp) return json(res, 200, { ahead_by: 1, behind_by: 0, status: 'ahead' });
  const byName = /^\/compare\/([^/]+)\.\.\.([^/]+)$/.exec(rest);
  if (byName) {
    const [base, head] = [decodeURIComponent(byName[1]), decodeURIComponent(byName[2])];
    const known = ['main', 'nowhere', 'feature'];
    if (!known.includes(base) || !known.includes(head)) return notFound(res);
    if (head === 'nowhere') return json(res, 200, { status: 'identical', ahead_by: 0, behind_by: 0, total_commits: 0, commits: [] });
    const commits = Array.from({ length: 22 }, (_, i) => ({ sha: sha((i % 10).toString()), commit: { message: `Step ${i + 1}\n\nDetails`, author: { name: 'Stand In', date: `2024-05-${String(i + 1).padStart(2, '0')}T00:00:00Z` } } }));
    return json(res, 200, { status: 'ahead', ahead_by: 22, behind_by: 1, total_commits: 22, files: FILES.slice(0, 3), commits });
  }
  return notFound(res);
}

// ------------------------------------------------------------------ GraphQL

const check = (o) => ({ __typename: 'CheckRun', id: `CR_${o.name}`, databaseId: o.db ?? null, name: o.name, status: o.status ?? 'COMPLETED', conclusion: o.conclusion ?? null, startedAt: '2024-05-01T10:00:00Z', completedAt: o.status && o.status !== 'COMPLETED' ? null : '2024-05-01T10:05:00Z', detailsUrl: `https://ci.example/${o.name}`, isRequired: !!o.required, checkSuite: o.run ? { workflowRun: { databaseId: o.run, workflow: { name: 'CI' } } } : { workflowRun: null } });
const CHECKS = [
  check({ name: 'build', conclusion: 'SUCCESS', db: 11, run: 101, required: true }),
  check({ name: 'test', conclusion: 'FAILURE', db: 12, run: 101 }),
  check({ name: 'lint', status: 'IN_PROGRESS', db: 13, run: 101 }),
  check({ name: 'queued', status: 'QUEUED' }),
  check({ name: 'docs', conclusion: 'SKIPPED' }),
  check({ name: 'info', conclusion: 'NEUTRAL' }),
  check({ name: 'deploy', conclusion: 'CANCELLED', db: 14, run: 102 }),
  check({ name: 'old', conclusion: 'STALE' }),
  check({ name: 'timeout', conclusion: 'TIMED_OUT' }),
  { __typename: 'StatusContext', id: 'SC_1', context: 'ci/legacy', state: 'PENDING', targetUrl: null, createdAt: '2024-05-01T09:00:00Z', description: 'Waiting', isRequired: false },
  { __typename: 'StatusContext', id: 'SC_2', context: 'ci/ok', state: 'SUCCESS', targetUrl: 'https://ci.example/ok', createdAt: '2024-05-01T09:00:00Z', description: null, isRequired: true },
  { __typename: 'StatusContext', id: 'SC_3', context: 'ci/err', state: 'ERROR', createdAt: '2024-05-01T09:00:00Z', description: 'Broke' },
];
const commit = (i, extra = {}) => ({ commit: { oid: sha(String(i)), abbreviatedOid: String(i).repeat(7), messageHeadline: `Commit ${i}`, message: `Commit ${i}\n\nBody ${i}`, committedDate: `2024-05-0${i}T12:00:00Z`, authoredDate: i === 2 ? null : `2024-05-0${i}T11:00:00Z`, additions: i * 3, deletions: i, statusCheckRollup: i === 1 ? { state: 'SUCCESS' } : null, author: i === 3 ? { name: 'Ghost', user: null } : { name: 'Stand In', user: { login: 'standin' } }, ...extra } });

const ghUser = (login, typename = 'User') => ({ __typename: typename, login, avatarUrl: `https://avatars.example/${login}` });
const prNode = (n, extra = {}) => ({
  id: `PR_${n}`, number: n, title: n === 1 ? 'Add the feature' : n === 2 ? 'Fix the docs' : `Change ${n}`, state: n === 3 ? 'MERGED' : n === 2 ? 'CLOSED' : 'OPEN', isDraft: n === 2,
  createdAt: `2024-05-0${n}T00:00:00Z`, updatedAt: `2024-05-0${n}T06:00:00Z`, baseRefName: 'main', headRefName: n === 1 ? 'feature' : `topic-${n}`,
  author: n === 2 ? ghUser('dependabot', 'Bot') : n === 4 ? null : ghUser('standin'),
  assignees: { nodes: n === 1 ? [{ login: 'helper', avatarUrl: 'https://avatars.example/helper' }] : [] },
  labels: { nodes: n === 1 ? [{ name: 'bug', color: 'd73a4a' }] : [] },
  milestone: n === 1 ? { title: 'v1.0' } : null,
  comments: { totalCount: n }, commits: { totalCount: n + 1 }, changedFiles: n * 2,
  reviewDecision: n === 1 ? 'APPROVED' : n === 3 ? 'CHANGES_REQUESTED' : null, mergeable: 'MERGEABLE', mergeStateStatus: n === 1 ? 'CLEAN' : 'BLOCKED',
  reviewRequests: { nodes: n === 1 ? [{ requestedReviewer: { login: 'helper' } }, { requestedReviewer: { name: 'core-team' } }, { requestedReviewer: null }, { requestedReviewer: { login: 'reviewer2' } }] : [] },
  latestReviews: { nodes: n === 1 ? [{ author: { login: 'reviewer2' }, state: 'APPROVED', submittedAt: '2024-05-02T00:00:00Z' }, { author: null, state: 'COMMENTED', submittedAt: null }] : [] },
  rollup: { nodes: n === 1 ? [{ commit: { statusCheckRollup: { state: 'SUCCESS' } } }] : n === 2 ? [{ commit: { statusCheckRollup: null } }] : [] },
  ...extra,
});
const at = (d) => `2024-05-${d}T00:00:00Z`;
const TIMELINE = [
  { __typename: 'IssueComment', id: 'IC_1', databaseId: 31, author: { login: 'helper', avatarUrl: 'https://avatars.example/helper' }, body: 'Looks good', createdAt: at('02'), updatedAt: at('02'), viewerCanUpdate: false, url: 'https://github.com/c/31' },
  { __typename: 'IssueComment', id: 'IC_2', databaseId: 32, author: null, body: null, createdAt: at('02'), updatedAt: at('03'), viewerCanUpdate: true, url: 'https://github.com/c/32' },
  { __typename: 'PullRequestReview', id: 'PRR_1', author: { login: 'reviewer2', avatarUrl: null }, state: 'APPROVED', body: '', submittedAt: at('03'), createdAt: at('02'), url: 'https://github.com/r/1' },
  { __typename: 'PullRequestReview', id: 'PRR_2', author: { login: 'helper', avatarUrl: null }, state: 'PENDING', body: null, submittedAt: null, createdAt: at('04'), url: 'https://github.com/r/2' },
  { __typename: 'PullRequestCommit', commit: { oid: sha('c'), messageHeadline: 'First', committedDate: at('01'), author: { name: 'Stand In', user: { login: 'standin' } } } },
  { __typename: 'PullRequestCommit', commit: { oid: sha('d'), messageHeadline: 'Second', committedDate: at('01'), author: { name: 'Ghost', user: null } } },
  { __typename: 'PullRequestCommit', commit: { oid: sha('e'), messageHeadline: 'Third', committedDate: at('01'), author: null } },
  { __typename: 'LabeledEvent', createdAt: at('05'), actor: { login: 'standin' }, label: { name: 'bug' } },
  { __typename: 'UnlabeledEvent', createdAt: at('05'), actor: null, label: null },
  { __typename: 'AssignedEvent', createdAt: at('06'), actor: { login: 'standin' }, assignee: { login: 'helper' } },
  { __typename: 'UnassignedEvent', createdAt: at('06'), actor: { login: 'standin' }, assignee: {} },
  { __typename: 'ReviewRequestedEvent', createdAt: at('07'), actor: { login: 'standin' }, requestedReviewer: { name: 'core-team' } },
  { __typename: 'ReviewRequestRemovedEvent', createdAt: at('07'), actor: { login: 'standin' }, requestedReviewer: null },
  { __typename: 'MergedEvent', createdAt: at('08'), actor: { login: 'standin' }, commit: { oid: sha('9') }, mergeRefName: 'main' },
  { __typename: 'MergedEvent', createdAt: at('08'), actor: { login: 'standin' }, commit: null, mergeRefName: 'main' },
  { __typename: 'ClosedEvent', createdAt: at('09'), actor: { login: 'standin' } },
  { __typename: 'ReopenedEvent', createdAt: at('09'), actor: { login: 'standin' } },
  { __typename: 'RenamedTitleEvent', createdAt: at('10'), actor: { login: 'standin' }, previousTitle: 'Old', currentTitle: 'New' },
  { __typename: 'HeadRefForcePushedEvent', createdAt: at('10'), actor: { login: 'standin' } },
  { __typename: 'MilestonedEvent', createdAt: at('11'), actor: { login: 'standin' }, milestoneTitle: 'v1.0' },
  { __typename: 'DemilestonedEvent', createdAt: at('11'), actor: { login: 'standin' }, milestoneTitle: 'v1.0' },
  { __typename: 'ReadyForReviewEvent', createdAt: at('12'), actor: { login: 'standin' } },
  { __typename: 'ConvertToDraftEvent', createdAt: at('12'), actor: { login: 'standin' } },
  { __typename: 'BaseRefChangedEvent', createdAt: at('13'), actor: { login: 'standin' }, previousRefName: 'dev', currentRefName: 'main' },
  { __typename: 'SomethingNew', createdAt: at('14') },
];
const THREADS = [
  { id: 'RT_1', isResolved: false, isOutdated: false, viewerCanResolve: true, viewerCanUnresolve: false, path: 'src/app.ts', line: 2, diffSide: 'RIGHT', comments: { nodes: [
    { id: 'RC_1', databaseId: 41, author: { login: 'helper', avatarUrl: null }, body: 'Why?', createdAt: at('03'), updatedAt: at('03'), viewerCanUpdate: false, url: 'https://github.com/rc/41', path: 'src/app.ts', line: 2, originalLine: 2, diffHunk: '@@ -1 +1 @@', replyTo: null },
    { id: 'RC_2', databaseId: 42, author: { login: 'standin', avatarUrl: null }, body: null, createdAt: at('04'), updatedAt: at('04'), viewerCanUpdate: true, url: 'https://github.com/rc/42', path: 'src/app.ts', line: null, originalLine: null, diffHunk: null, replyTo: { databaseId: 41 } },
  ] } },
  { id: 'RT_2', isResolved: true, isOutdated: true, viewerCanResolve: false, viewerCanUnresolve: true, path: 'old.txt', line: null, diffSide: 'LEFT', comments: null },
];
function details(number) {
  if (number === 2)
    return { viewerPermission: 'READ', pullRequest: { ...prNode(2), body: null, url: 'https://github.com/standco/widgets/pull/2', merged: false, mergedAt: null, mergedBy: null, mergeCommit: null, closedAt: at('03'), additions: 0, deletions: 0, headRefOid: sha('2'), headRepository: null, viewerCanUpdate: false, viewerDidAuthor: false, allLabels: null, closingIssuesReferences: null, reviewThreads: null, timelineItems: null, checks: null } };
  const node = prNode(number);
  return {
    viewerPermission: 'ADMIN',
    pullRequest: {
      ...node,
      body: 'Adds the feature.', url: `https://github.com/standco/widgets/pull/${number}`, merged: false, mergedAt: null, mergedBy: { login: 'standin' }, mergeCommit: { oid: sha('7') }, closedAt: null, additions: 12, deletions: 3,
      headRefOid: sha('1'), headRepository: { nameWithOwner: 'standco/widgets' }, viewerCanUpdate: true, viewerDidAuthor: true,
      allLabels: { nodes: [{ id: 'L1', name: 'bug', color: 'd73a4a', description: 'Broken' }] },
      milestone: { title: 'v1.0', number: 1 },
      closingIssuesReferences: { nodes: [{ number: 11, title: 'Feature request', url: 'https://github.com/standco/widgets/issues/11', state: 'OPEN' }] },
      reviewThreads: { nodes: THREADS },
      timelineItems: { pageInfo: { hasNextPage: false }, nodes: TIMELINE },
      checks: { nodes: [{ commit: { statusCheckRollup: { state: 'FAILURE', contexts: { nodes: CHECKS } } } }] },
    },
  };
}

// ------------------------------------------------------------------ merge (gh:preMerge / gh:merge)

const run = (name, status, conclusion, isRequired) => ({ __typename: 'CheckRun', id: `CR_${name}`, databaseId: name.length, name, status, conclusion, startedAt: '2024-05-01T10:00:00Z', completedAt: null, detailsUrl: null, isRequired, checkSuite: null });
const rollup = (nodes) => ({ nodes: [{ commit: { statusCheckRollup: { contexts: { nodes } } } }] });
const MERGE_PRS = {
  1: { title: 'Ready one', state: 'OPEN', isDraft: false, mergeable: 'MERGEABLE', mergeStateStatus: 'CLEAN', reviewDecision: 'APPROVED', baseRefName: 'main', headRefName: 'feature', mergeCommit: null, reviewThreads: { nodes: [{ isResolved: true }, { isResolved: false }] }, commits: rollup([run('build', 'COMPLETED', 'FAILURE', true), run('lint', 'COMPLETED', 'SUCCESS', false), { __typename: 'StatusContext', id: 'SC_1', context: 'ci/legacy', state: 'PENDING', targetUrl: null, createdAt: '2024-05-01T10:00:00Z', description: null, isRequired: false }]) },
  2: { title: 'Done', state: 'MERGED', isDraft: false, mergeable: 'UNKNOWN', mergeStateStatus: 'UNKNOWN', reviewDecision: null, baseRefName: 'main', headRefName: 'old', mergeCommit: { oid: 'abcdef1234567890abcdef1234567890abcdef12' }, reviewThreads: { nodes: [] }, commits: rollup([]) },
  3: { title: 'Closed draft', state: 'CLOSED', isDraft: true, mergeable: 'CONFLICTING', mergeStateStatus: 'BEHIND', reviewDecision: 'REVIEW_REQUIRED', baseRefName: 'feature', headRefName: 'topic', mergeCommit: null, reviewThreads: { nodes: [] }, commits: { nodes: [] } },
  4: { title: 'Ruled', state: 'OPEN', isDraft: false, mergeable: 'UNKNOWN', mergeStateStatus: 'BLOCKED', reviewDecision: 'REVIEW_REQUIRED', baseRefName: 'ruled', headRefName: 'topic', mergeCommit: null, reviewThreads: { nodes: [{ isResolved: false }] }, commits: rollup([run('build', 'IN_PROGRESS', null, true), run('docs', 'QUEUED', null, false)]) },
  5: { title: 'Unreadable rules', state: 'OPEN', isDraft: false, mergeable: 'MERGEABLE', mergeStateStatus: 'DIRTY', reviewDecision: 'CHANGES_REQUESTED', baseRefName: 'unreadable', headRefName: 'topic', mergeCommit: null, reviewThreads: { nodes: [] }, commits: rollup([run('build', 'COMPLETED', 'CANCELLED', false)]) },
  6: { number: 6, state: 'OPEN' },
  7: { title: 'Echo', state: 'OPEN', isDraft: false, mergeable: 'MERGEABLE', mergeStateStatus: 'CLEAN', reviewDecision: 'APPROVED', baseRefName: 'main', headRefName: 'feature', mergeCommit: null, reviewThreads: { nodes: [] }, commits: rollup([run('lint', 'COMPLETED', 'SUCCESS', true)]) },
};
const MERGE_REPO = {
  1: { viewerPermission: 'WRITE', mergeCommitAllowed: true, squashMergeAllowed: true, rebaseMergeAllowed: true, viewerDefaultMergeMethod: 'SQUASH' },
  4: { viewerPermission: 'ADMIN', mergeCommitAllowed: true, squashMergeAllowed: false, rebaseMergeAllowed: true, viewerDefaultMergeMethod: 'MERGE' },
  3: { viewerPermission: 'READ', mergeCommitAllowed: false, squashMergeAllowed: false, rebaseMergeAllowed: false, viewerDefaultMergeMethod: null },
  6: { viewerPermission: 'TRIAGE' },
};
const mergeHead = (n) => sha(String(n));

function mergeState(v) {
  const n = Number(v.number);
  const pr = MERGE_PRS[n];
  const repo = MERGE_REPO[n] ?? MERGE_REPO[1];
  return { data: { repository: { ...repo, pullRequest: pr ? { number: n, headRefOid: n === 6 ? undefined : mergeHead(n), ...pr } : null } } };
}

function mergeRoutes(req, res, rest, raw) {
  if (rest === '/rules/branches/ruled') {
    return json(res, 200, [
      { type: 'pull_request', ruleset_source: 'standco/widgets', parameters: { required_approving_review_count: 2, required_review_thread_resolution: true, dismiss_stale_reviews_on_push: true } },
      { type: 'required_status_checks', parameters: { required_status_checks: [{ context: 'build' }, { context: 'lint' }], strict_required_status_checks_policy: true } },
      { type: 'required_signatures' },
      { type: 'required_linear_history' },
      { type: 'required_deployments', parameters: { required_deployment_environments: ['staging', 'production'] } },
      { type: 'brand_new_rule' },
    ]);
  }
  if (rest === '/rules/branches/unreadable') return json(res, 403, { message: 'Resource not accessible by integration' });
  if (/^\/rules\/branches\//.test(rest)) return json(res, 200, []);
  if (rest === '/branches/ruled') return json(res, 200, { name: 'ruled', protected: true, protection: { required_status_checks: { contexts: ['build', 'lint'] } } });
  if (rest === '/branches/unreadable') return notFound(res);
  const m = /^\/pulls\/(\d+)\/merge$/.exec(rest);
  if (m && req.method === 'PUT') {
    let body = {};
    try {
      body = JSON.parse(raw);
    } catch {
      /* empty */
    }
    const n = Number(m[1]);
    if (/echo/.test(raw)) return json(res, 422, { message: `echo PUT ${rest} ${canon(body)}` });
    if (n === 1) return json(res, 200, { merged: true, sha: '1234567890abcdef1234567890abcdef12345678', message: 'Pull Request successfully merged' });
    if (n === 4) return json(res, 409, { message: 'Head branch was modified. Review and try the merge again.' });
    if (n === 5) return json(res, 409, { message: 'Base branch was modified. Review and try the merge again.' });
    if (n === 7) return json(res, 200, { merged: false, message: 'Merge pending' });
    return json(res, 405, { message: 'Pull Request is not mergeable' });
  }
  return null;
}

function graphql(body) {
  const q = String(body.query ?? '');
  const v = body.variables ?? {};
  const owner = v.o ?? v.owner;
  const name = v.n ?? v.name;
  const number = v.number;
  const known = owner === OWNER && name === NAME;
  const nullRepo = { data: { repository: null }, errors: [{ type: 'NOT_FOUND', path: ['repository'], message: `Could not resolve to a Repository with the name '${owner}/${name}'.` }] };
  if (/viewerDefaultMergeMethod/.test(q)) return known ? mergeState(v) : nullRepo;
  if (/ReviewThread\(input: \{ threadId: \$id \}\)/.test(q)) {
    if (v.id === 'ECHO') return { data: null, errors: [{ type: 'UNPROCESSABLE', message: `echo ${canon({ query: q, variables: v })}` }] };
    return { data: { resolveReviewThread: { thread: { id: v.id, isResolved: /\bresolveReviewThread/.test(q) } } } };
  }
  if (/viewer \{\s+login name avatarUrl/.test(q)) {
    const day = (date, n, l) => ({ date, contributionCount: n, contributionLevel: l });
    return {
      data: {
        viewer: {
          login: STANDIN.login, name: null, avatarUrl: 'https://avatars.example/standin', url: 'https://github.com/standin', bio: '', company: 'Stand Co', location: null, websiteUrl: 'https://standin.example', twitterUsername: '', isHireable: null, createdAt: '2020-01-01T00:00:00Z',
          followers: { totalCount: 3 }, following: { totalCount: 4 }, repositories: { totalCount: 5 }, starredRepositories: { totalCount: 6 },
          organizations: { nodes: [{ login: OWNER, avatarUrl: 'https://avatars.example/o' }, null] },
          contributionsCollection: {
            contributionYears: [2022, 2024, 2023],
            totalCommitContributions: 10, totalPullRequestContributions: 2, totalPullRequestReviewContributions: 1, totalIssueContributions: 0, totalRepositoriesWithContributedCommits: 2,
            contributionCalendar: { totalContributions: `${v.from}..${v.to}`, weeks: [{ contributionDays: [day('2024-01-01', 0, 'NONE'), day('2024-01-02', 2, 'FIRST_QUARTILE'), day('2024-01-03', 3, 'SECOND_QUARTILE')] }, { contributionDays: [day('2024-01-04', 0, 'NONE'), day('2024-01-05', 1, 'THIRD_QUARTILE'), day('2024-01-06', 4, 'FOURTH_QUARTILE'), day('2024-01-07', 0, 'ODD')] }] },
            commitContributionsByRepository: [{ repository: { nameWithOwner: `${OWNER}/${NAME}` }, contributions: { totalCount: 9 } }],
          },
        },
      },
    };
  }
  if (/viewer \{ repositories\(first: 30/.test(q)) {
    if (v.after === 'boom') return { data: null, errors: [{ type: 'FORBIDDEN', message: 'Resource not accessible by integration' }] };
    if (v.after) return { data: { viewer: { repositories: { totalCount: 2, pageInfo: { endCursor: null, hasNextPage: false }, nodes: [] } } } };
    return {
      data: {
        viewer: {
          repositories: {
            totalCount: 2,
            pageInfo: { endCursor: 'v1', hasNextPage: true },
            nodes: [
              { nameWithOwner: `${OWNER}/${NAME}`, name: NAME, owner: { login: OWNER }, url: 'https://github.com/x', description: null, isPrivate: true, isFork: false, isArchived: false, diskUsage: 120, stargazerCount: 5, forkCount: 2, pushedAt: '2024-05-01T00:00:00Z', viewerPermission: 'ADMIN', primaryLanguage: { name: 'TypeScript', color: '#3178c6' }, defaultBranchRef: { name: 'main', target: { history: { totalCount: 42 } } }, refs: { totalCount: 3 }, collaborators: { totalCount: 4 } },
              null,
              { nameWithOwner: 'standin/bare', name: 'bare', owner: { login: 'standin' }, url: 'https://github.com/y', isPrivate: false, isFork: true, isArchived: true, diskUsage: null, stargazerCount: 0, forkCount: 0, primaryLanguage: null, defaultBranchRef: null, collaborators: null },
            ],
          },
        },
      },
    };
  }
  if (/search\(query: \$q/.test(q)) {
    const repo = /repo:(\S+)/.exec(String(v.q ?? ''))?.[1];
    if (repo === `${OWNER}/locked`) return { data: null, errors: [{ type: 'FORBIDDEN', message: 'Resource not accessible by personal access token' }] };
    if (repo !== `${OWNER}/${NAME}` || /label:nothing|mentions:nosearch/.test(v.q)) return { data: { search: { issueCount: 0, pageInfo: { endCursor: null, hasNextPage: false }, nodes: [] } } };
    if (v.after) return { data: { search: { issueCount: 3, pageInfo: { endCursor: 's2', hasNextPage: false }, nodes: [prNode(3)] } } };
    return { data: { search: { issueCount: 3, pageInfo: { endCursor: 's1', hasNextPage: true }, nodes: [prNode(1), {}, prNode(2)] } } };
  }
  const locked = owner === OWNER && name === 'locked';
  if (locked) {
    if (/pullRequests\(first: 1\) \{ totalCount \}/.test(q)) return { data: { repository: { pullRequests: { totalCount: 3 } } } };
    if (/open: pullRequests\(states: OPEN\)/.test(q))
      return { data: { repository: { open: null, closed: null, merged: null } }, errors: ['open', 'closed', 'merged'].map((k) => ({ type: 'FORBIDDEN', path: ['repository', k], message: 'Resource not accessible by personal access token' })) };
    return { data: null, errors: [{ type: 'FORBIDDEN', message: 'Resource not accessible by personal access token' }] };
  }
  if (!known) return nullRepo;
  if (/open: pullRequests\(states: OPEN\)/.test(q)) return { data: { repository: { open: { totalCount: 2 }, closed: { totalCount: 1 }, merged: { totalCount: 1 } } } };
  if (/refs\(refPrefix: \$p, first: 100/.test(q)) {
    const c = (d, extra = {}) => ({ __typename: 'Commit', oid: HEAD, committedDate: d, messageHeadline: 'Headline', author: { name: 'Stand In', user: { login: 'standin' } }, ...extra });
    if (v.p === 'refs/heads/') return { data: { repository: { refs: { nodes: [{ name: 'main', target: c('2024-05-03T00:00:00Z') }, { name: 'feature', target: c(null, { author: { name: 'Bob', user: null }, messageHeadline: null }) }, { name: 'stray', target: null }] } } } };
    return { data: { repository: { refs: { nodes: [{ name: 'v1.1', target: { __typename: 'Tag', target: c('2024-04-01T00:00:00Z') } }, { name: 'v1.0', target: c('2024-01-01T00:00:00Z', { author: null }) }, { name: 'v0.9', target: { __typename: 'Tag', target: null } }, null, { name: 'after-null', target: c('2024-01-02T00:00:00Z') }] } } } };
  }
  if (/pullRequests\(first: 50/.test(q)) {
    const nodes = v.after ? [prNode(4)] : [prNode(1), prNode(2), prNode(3)];
    return { data: { repository: { pullRequests: { totalCount: 4, pageInfo: { endCursor: v.after ? 'r2' : 'r1', hasNextPage: !v.after }, nodes } } } };
  }
  if (/object\(expression: \$expr\)/.test(q)) {
    if (number === 6) return { data: null, errors: [{ type: 'RATE_LIMITED', message: 'API rate limit exceeded for user ID 1.' }] };
    if (v.expr === 'nowhere') return { data: { repository: { object: null } } };
    if (v.expr === 'bare') return { data: { repository: { object: { oid: sha('b'), messageHeadline: null, committedDate: null, statusCheckRollup: null } } } };
    const withRequired = /isRequired/.test(q);
    const contexts = CHECKS.map((c) => (withRequired ? c : Object.fromEntries(Object.entries(c).filter(([k]) => k !== 'isRequired'))));
    return { data: { repository: { object: { oid: HEAD, messageHeadline: 'More', committedDate: '2024-06-01T00:00:00Z', statusCheckRollup: { state: 'FAILURE', contexts: { nodes: contexts } } } } } };
  }

  if (/pullRequests\(first: 1\) \{ totalCount \}/.test(q)) return { data: { repository: { pullRequests: { totalCount: 12 } } } };
  if (/defaultBranchRef/.test(q))
    return { data: { repository: { defaultBranchRef: { name: 'main' }, isPrivate: true, owner: { __typename: 'Organization' }, viewerPermission: 'WRITE', mergeCommitAllowed: true, squashMergeAllowed: true, rebaseMergeAllowed: false } } };
  if (/refs\(refPrefix: "refs\/heads\/"/.test(q)) {
    if (!v.after)
      return { data: { repository: { refs: { nodes: [{ name: 'main', target: { committedDate: '2024-05-03T00:00:00Z' } }, { name: 'zeta', target: { committedDate: '2024-05-01T00:00:00Z' } }, { name: 'tagless', target: null }], pageInfo: { hasNextPage: true, endCursor: 'b1' } } } } };
    return { data: { repository: { refs: { nodes: [{ name: 'alpha', target: { committedDate: '2024-05-01T00:00:00Z' } }, { name: 'feature/new', target: { committedDate: '2024-05-04T00:00:00Z' } }], pageInfo: { hasNextPage: false, endCursor: 'b2' } } } } };
  }
  if (number === 6) return { data: null, errors: [{ type: 'RATE_LIMITED', message: 'API rate limit exceeded for user ID 1.' }] };
  if (number === 7) return { data: null, errors: [{ type: 'FORBIDDEN', message: 'Resource not accessible by integration' }] };
  if (number === 9) return { data: { repository: { pullRequest: null } }, errors: [{ type: 'NOT_FOUND', path: ['repository', 'pullRequest'], message: 'Could not resolve to a PullRequest with the number of 9.' }] };
  if (/closingIssuesReferences/.test(q)) return { data: { repository: details(number) } };
  if (/checks: commits\(last: 1\)/.test(q)) {
    const rollup = number === 1 || number === 8 ? { state: 'FAILURE', contexts: { nodes: CHECKS } } : null;
    const data = { repository: { pullRequest: { checks: { nodes: [{ commit: { statusCheckRollup: rollup } }] } } } };
    if (number === 8) return { data, errors: [{ type: 'FORBIDDEN', path: ['repository', 'pullRequest', 'x'], message: 'Forbidden branch' }] };
    return { data };
  }
  if (/commits\(first: 100, after: \$after\)/.test(q)) {
    if (number === 3 && /changedFilesIfAvailable/.test(q)) return { data: null, errors: [{ type: 'UNPROCESSABLE', message: "Field 'changedFilesIfAvailable' doesn't exist on type 'Commit'" }] };
    if (number === 2) return { data: { repository: { pullRequest: { commits: { totalCount: 0, pageInfo: { endCursor: null, hasNextPage: false }, nodes: [] } } } } };
    const files = /changedFilesIfAvailable/.test(q);
    const nodes = v.after === 'c2' ? [commit(3)] : [commit(1, files ? { changedFilesIfAvailable: 4 } : {}), commit(2)];
    return { data: { repository: { pullRequest: { commits: { totalCount: 3, pageInfo: { endCursor: v.after === 'c2' ? 'c3' : 'c2', hasNextPage: v.after !== 'c2' }, nodes } } } } };
  }
  return { data: null, errors: [{ type: 'INTERNAL', message: 'The stand-in does not know this query.' }] };
}

// ------------------------------------------------------------------ App and other credentials

// A test-only GitHub App (scripts/fixture-github-app.json): its JWTs are checked with the public key.
const APP = JSON.parse(fs.readFileSync(path.join(__dirname, 'fixture-github-app.json'), 'utf8'));
const INSTALL_TOKEN = 'ghs_standin_install_0001';
const WORKFLOW_TOKEN = 'ghs_standin_workflow_0001';
let workflowsAsked = false;
// A valid token of another user, for "token belongs to another account".
const OTHER_TOKEN = 'gbfix_other_token_0002';
// The same account's second sign-in: the one Git itself has saved (tests/sign_in.rs).
const GIT_TOKEN = 'gbfix_standin_token_0002';

function validJwt(authorization) {
  const m = /^Bearer ([A-Za-z0-9_-]+)\.([A-Za-z0-9_-]+)\.([A-Za-z0-9_-]+)$/.exec(authorization ?? '');
  if (!m) return false;
  const ok = crypto.verify('RSA-SHA256', Buffer.from(`${m[1]}.${m[2]}`), APP.publicKey, Buffer.from(m[3], 'base64url'));
  if (!ok) return false;
  const payload = JSON.parse(Buffer.from(m[2], 'base64url').toString('utf8'));
  const now = Math.floor(Date.now() / 1000);
  return payload.iss === String(APP.appId) && payload.exp > now && payload.iat <= now;
}

// Actions secrets are sealed (libsodium crypto_box_seal) for this key pair; the stand-in opens them.
const SECRETS_KEYS = nacl.box.keyPair.fromSecretKey(new Uint8Array(32).fill(7));
function openSealed(b64) {
  const sealed = Buffer.from(String(b64 ?? ''), 'base64');
  if (sealed.length < 48) return null;
  const epk = sealed.subarray(0, 32);
  const both = Buffer.concat([epk, Buffer.from(SECRETS_KEYS.publicKey)]);
  const nonce = blake2b(both, { dkLen: 24 });
  const out = nacl.box.open(new Uint8Array(sealed.subarray(32)), nonce, new Uint8Array(epk), SECRETS_KEYS.secretKey);
  return out ? Buffer.from(out).toString('utf8') : null;
}

/** Secret writes: the value must open with the key pair; ECHO answers with what was stored. */
function secretWrite(req, res, url, raw) {
  const p = url.pathname.replace(/^\/api\/v3/, '');
  if (/\/secrets\/public-key$/.test(p)) return json(res, 200, { key_id: 'kid-0001', key: Buffer.from(SECRETS_KEYS.publicKey).toString('base64') });
  const m = /\/secrets\/([^/]+)$/.exec(p);
  if (!m || req.method !== 'PUT') return null;
  let body = {};
  try {
    body = JSON.parse(raw);
  } catch {
    /* empty */
  }
  const value = openSealed(body.encrypted_value);
  if (value === null) return json(res, 422, { message: 'Bad encrypted value' });
  if (m[1] === 'ECHO') return json(res, 422, { message: `echo PUT ${p} ${canon({ ...body, encrypted_value: `<sealed ${value}>` })}` });
  return json(res, 201, {});
}

// ------------------------------------------------------------------ server

function start(port = STANDIN.port) {
  const server = https.createServer({ key: tls.key, cert: tls.cert }, (req, res) => {
    const url = new URL(req.url, `https://127.0.0.1:${port}`);
    // Pre-signed log downloads: another host on GitHub, fetched without credentials.
    if (url.pathname.startsWith('/blob/')) {
      if (req.headers.authorization) return json(res, 400, { message: 'Credentials were sent to the log storage' });
      const blob = BLOBS[url.pathname];
      if (!blob) return json(res, 403, { message: 'Expired' });
      res.writeHead(200, { 'content-type': blob[0] });
      return res.end(blob[1]);
    }
    const auth = req.headers.authorization ?? '';
    const apiPath = url.pathname.replace(/^\/api\/v3/, '');
    const bad = () => json(res, 401, { message: 'Bad credentials', documentation_url: 'https://docs.github.com/rest' });
    // A GitHub App authenticates as itself with a JWT, only on its own endpoints.
    // An App's public page answers anyone (github:detectApp finds the App ID from a key's file name).
    if (apiPath.startsWith('/apps/') && req.method === 'GET') {
      return apiPath === '/apps/fixture-app' ? json(res, 200, { id: Number(APP.appId), slug: 'fixture-app', name: 'Fixture App' }) : notFound(res);
    }
    if (apiPath === '/app' || apiPath.startsWith('/app/') || /^\/repos\/[^/]+\/[^/]+\/installation$/.test(apiPath)) {
      if (!validJwt(auth)) return bad();
      if (apiPath === '/app') return json(res, 200, { id: Number(APP.appId), slug: 'fixture-app', name: 'Fixture App', owner: { login: OWNER } });
      if (apiPath === '/app/installations') return json(res, 200, [{ id: Number(APP.installationId), account: { login: OWNER }, target_type: 'Organization', repository_selection: 'selected', permissions: { contents: 'write', metadata: 'read', pull_requests: 'write' } }]);
    } else if ([`Bearer ${OTHER_TOKEN}`, `token ${OTHER_TOKEN}`].includes(auth)) {
      if (apiPath === '/user') return json(res, 200, { login: 'someone-else', name: null, id: 2 }, { 'x-oauth-scopes': '' });
      if (apiPath === '/user/orgs') return json(res, 200, []);
      return bad();
    } else if (![`Bearer ${STANDIN.token}`, `token ${STANDIN.token}`, `Bearer ${GIT_TOKEN}`, `token ${GIT_TOKEN}`, `Bearer ${INSTALL_TOKEN}`, `token ${INSTALL_TOKEN}`, `Bearer ${WORKFLOW_TOKEN}`, `token ${WORKFLOW_TOKEN}`].includes(auth)) return bad();
    let raw = '';
    req.on('data', (d) => (raw += d));
    req.on('end', () => {
      if (req.method === 'POST' && url.pathname === '/api/graphql') {
        let body = {};
        try {
          body = JSON.parse(raw);
        } catch {
          return json(res, 400, { message: 'Problems parsing JSON' });
        }
        return json(res, 200, graphql(body));
      }
      if (url.pathname.startsWith('/api/v3/')) {
        const sw = secretWrite(req, res, url, raw);
        if (sw !== null) return sw;
        return rest(req, res, url, raw);
      }
      return notFound(res);
    });
  });
  return new Promise((resolve, reject) => {
    server.once('error', reject);
    server.listen(port, '127.0.0.1', () => resolve(server));
  });
}

module.exports = { start };

if (require.main === module) {
  // node scripts/github-standin.cjs [<port> <address of the Git stand-in>]
  const port = Number(process.argv[2]) || STANDIN.port;
  start(port).then(() => console.log(`stand-in listening on https://127.0.0.1:${port}/api/v3`));
}
