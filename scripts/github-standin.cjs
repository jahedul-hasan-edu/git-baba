'use strict';
// A local, deterministic stand-in for the GitHub API (REST under /api/v3, GraphQL at /api/graphql),
// so the recorder and the gate exercise the GitHub channels without the network or a real account.
// Stateless: every answer depends on the request only. Serves https://127.0.0.1:<port> with the
// throw-away certificate in fixture-github-tls.json; only the token in fixtures.cjs is accepted.
//
// Repository standco/widgets has the data; standco/gone does not exist. Pull request numbers pick
// the case: 1 full, 2 empty, 3 needs the lighter commits query, 4 server error, 5 token not allowed,
// 6 rate limited, 7 forbidden, 8 partial data, 9 missing, 10 rate limited (REST).

const https = require('node:https');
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

const patch = (lines) => lines.join('\n');
const FILES = [
  { filename: 'src/app.ts', status: 'modified', additions: 2, deletions: 1, changes: 3, patch: patch(['@@ -1,3 +1,4 @@', ' import x;', '-old();', '+fresh();', '+more();', ' end;']) },
  { filename: 'docs/new.md', status: 'added', additions: 2, deletions: 0, changes: 2, patch: patch(['@@ -0,0 +1,2 @@', '+# New', '+text']) },
  { filename: 'old.txt', status: 'removed', additions: 0, deletions: 1, changes: 1, patch: patch(['@@ -1 +0,0 @@', '-gone']) },
  { filename: 'lib/moved.ts', previous_filename: 'lib/orig.ts', status: 'renamed', additions: 0, deletions: 0, changes: 0 },
  { filename: 'logo.png', status: 'modified', additions: 0, deletions: 0, changes: 0 },
  { filename: 'data/huge.json', status: 'modified', additions: 9000, deletions: 10, changes: 9010 },
];

function rest(req, res, url) {
  const p = url.pathname.replace(/^\/api\/v3/, '');
  if (p === '/user') return json(res, 200, { login: STANDIN.login, name: 'Stand In', id: 1 }, { 'x-oauth-scopes': 'repo, workflow' });
  if (p === '/user/orgs') return json(res, 200, []);
  const m = /^\/repos\/([^/]+)\/([^/]+)(\/.*)?$/.exec(p);
  if (!m || m[1] !== OWNER || m[2] !== NAME) return notFound(res);
  const rest = m[3] ?? '';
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
  if (rest === '/labels') return json(res, 200, [{ id: 1, name: 'bug', color: 'd73a4a', description: "Something isn't working" }, { id: 2, name: 'docs', color: '0075ca', description: null }]);
  if (rest === '/milestones') return json(res, 200, [{ number: 1, title: 'v1.0', state: 'open', due_on: '2025-01-01T08:00:00Z' }]);
  if (rest === '/assignees') return json(res, 200, [{ login: 'standin', avatar_url: 'https://avatars.example/u/1' }, { login: 'helper', avatar_url: 'https://avatars.example/u/2' }]);
  if (rest === '/tags')
    return page === 1
      ? json(res, 200, [{ name: 'v1.1', commit: { sha: sha('a') } }, { name: 'broken' }], next(2))
      : json(res, 200, [{ name: 'v1.0', commit: { sha: sha('b') } }]);
  if (rest === '/branches/main') return json(res, 200, { name: 'main', commit: { sha: HEAD } });
  if (rest === '/branches/nowhere') return json(res, 200, { name: 'nowhere', commit: { sha: HEAD } });
  const cmp = /^\/compare\/([0-9a-f]{40})\.\.\.([0-9a-f]{40})$/.exec(rest);
  if (cmp) return json(res, 200, { ahead_by: 1, behind_by: 0, status: 'ahead' });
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

function graphql(body) {
  const q = String(body.query ?? '');
  const v = body.variables ?? {};
  const owner = v.o ?? v.owner;
  const name = v.n ?? v.name;
  const number = v.number;
  const known = owner === OWNER && name === NAME;
  const nullRepo = { data: { repository: null }, errors: [{ type: 'NOT_FOUND', path: ['repository'], message: `Could not resolve to a Repository with the name '${owner}/${name}'.` }] };
  if (!known) return nullRepo;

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

// ------------------------------------------------------------------ server

function start(port = STANDIN.port) {
  const server = https.createServer({ key: tls.key, cert: tls.cert }, (req, res) => {
    const url = new URL(req.url, `https://127.0.0.1:${port}`);
    // GitHubService sends "token <t>", the session client "Bearer <t>".
    if (![`Bearer ${STANDIN.token}`, `token ${STANDIN.token}`].includes(req.headers.authorization ?? '')) return json(res, 401, { message: 'Bad credentials', documentation_url: 'https://docs.github.com/rest' });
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
      if (url.pathname.startsWith('/api/v3/')) return rest(req, res, url);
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
  start().then(() => console.log(`stand-in listening on ${STANDIN.apiBase}`));
}
