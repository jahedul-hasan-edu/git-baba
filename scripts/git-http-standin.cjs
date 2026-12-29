'use strict';
// A local Git server over HTTP for the sign-in tests (src-tauri/tests/sign_in.rs): Git's own
// `git http-backend` behind HTTP Basic auth. Only the given user name and token get in; everything
// else is refused with 401, so a push that arrives proves the app sent the right credentials.
//
//   node scripts/git-http-standin.cjs <folder with bare repositories> <user> <token> [<other token> <App token>]
//
// Hooks of the repositories see which token was used: GB_TOKEN is "first", "other", or "app".
// As a proxy (Git's http.proxy) it answers for https://github.com too, with the test's certificate.
// Prints "listening <port>", then one line per request: "ok" or "refused", method and path.

const fs = require('node:fs');
const http = require('node:http');
const path = require('node:path');
const tls = require('node:tls');
const zlib = require('node:zlib');
const { spawn } = require('node:child_process');

const [root, user, ...tokens] = process.argv.slice(2);
const basic = (t) => `Basic ${Buffer.from(`${user}:${t}`).toString('base64')}`;

const server = http.createServer((req, res) => {
  const url = new URL(req.url, 'http://127.0.0.1');
  const used = ['first', 'other', 'app', 'app-workflows'][tokens.findIndex((t) => req.headers.authorization === basic(t))];
  const allowed = !!used;
  const sent = allowed ? 'ok' : req.headers.authorization ? 'refused' : 'anonymous';
  console.log(`${sent} ${req.method} ${url.pathname}`);
  if (!allowed) {
    res.writeHead(401, { 'www-authenticate': 'Basic realm="git"' });
    return res.end();
  }
  // A download that never comes, to cancel: "gone" is printed once Git has hung up.
  if (req.method === 'POST' && url.pathname.includes('/have-stuck.git/')) {
    res.on('close', () => console.log(`gone ${req.method} ${url.pathname}`));
    return;
  }
  const cgi = spawn('git', ['http-backend'], {
    windowsHide: true,
    env: {
      ...process.env,
      GIT_PROJECT_ROOT: root,
      GIT_HTTP_EXPORT_ALL: '1',
      REMOTE_USER: user,
      GB_TOKEN: used,
      REQUEST_METHOD: req.method,
      PATH_INFO: url.pathname,
      QUERY_STRING: url.search.slice(1),
      CONTENT_TYPE: req.headers['content-type'] ?? '',
      GIT_PROTOCOL: req.headers['git-protocol'] ?? '',
    },
  });
  const body = req.headers['content-encoding'] === 'gzip' ? req.pipe(zlib.createGunzip()) : req;
  body.pipe(cgi.stdin);
  cgi.stdin.on('error', () => undefined);
  const out = [];
  cgi.stdout.on('data', (d) => out.push(d));
  cgi.on('close', () => {
    // CGI: headers, an empty line, then the body.
    const all = Buffer.concat(out);
    const end = all.indexOf('\r\n\r\n');
    const headers = {};
    let status = 200;
    for (const line of all.subarray(0, Math.max(end, 0)).toString('latin1').split('\r\n')) {
      const i = line.indexOf(':');
      if (i < 0) continue;
      const [k, v] = [line.slice(0, i), line.slice(i + 1).trim()];
      if (k.toLowerCase() === 'status') status = Number.parseInt(v, 10);
      else headers[k] = v;
    }
    res.writeHead(end < 0 ? 500 : status, headers);
    res.end(end < 0 ? '' : all.subarray(end + 4));
  });
});
server.on('connect', (req, socket) => {
  const { key, cert } = JSON.parse(fs.readFileSync(path.join(__dirname, 'fixture-github-tls.json'), 'utf8'));
  socket.on('error', () => undefined);
  socket.write('HTTP/1.1 200 OK\r\n\r\n');
  const secure = new tls.TLSSocket(socket, { isServer: true, key, cert });
  secure.on('error', () => undefined);
  server.emit('connection', secure);
});
server.listen(0, '127.0.0.1', () => console.log(`listening ${server.address().port}`));
