// Builds the fixture repositories that recorded cases refer to, deterministically: fixed
// authors and dates give the same commit hashes on every run, so the recording (scripts/record.cjs)
// and the replay (src-tauri/tests/gate.rs) see identical repositories.
//
//   node scripts/fixtures.cjs <dir>   →  <dir>/userData/repositories.json + <dir>/repos/*
'use strict';
const { execFileSync } = require('node:child_process');
const fs = require('node:fs');
const path = require('node:path');

const IDS = { main: 'fixtureMain01', empty: 'fixtureEmpty01', missing: 'fixtureMissing01', plain: 'fixturePlain01', broken: 'fixtureBroken01' };

function build(dir) {
  fs.rmSync(dir, { recursive: true, force: true });
  const repos = path.join(dir, 'repos');
  const userData = path.join(dir, 'userData');
  fs.mkdirSync(repos, { recursive: true });
  fs.mkdirSync(userData, { recursive: true });

  let tick = 0;
  const git = (cwd, ...args) => {
    tick++;
    const date = `2024-01-01T00:${String(Math.floor(tick / 60)).padStart(2, '0')}:${String(tick % 60).padStart(2, '0')}Z`;
    return execFileSync('git', ['-c', 'core.autocrlf=false', '-c', 'commit.gpgsign=false', '-c', 'tag.gpgsign=false', '-c', 'core.hooksPath=', ...args], {
      cwd,
      encoding: 'utf8',
      env: {
        ...process.env,
        GIT_AUTHOR_NAME: 'Fixture Author',
        GIT_AUTHOR_EMAIL: 'author@fixture.test',
        GIT_COMMITTER_NAME: 'Fixture Author',
        GIT_COMMITTER_EMAIL: 'author@fixture.test',
        GIT_AUTHOR_DATE: date,
        GIT_COMMITTER_DATE: date,
        GIT_CONFIG_NOSYSTEM: '1',
      },
    });
  };
  const write = (repo, file, text) => {
    fs.mkdirSync(path.dirname(path.join(repo, file)), { recursive: true });
    fs.writeFileSync(path.join(repo, file), text);
  };

  // main: history, a feature branch, a stash, staged / unstaged / untracked / renamed changes.
  const main = path.join(repos, 'main');
  fs.mkdirSync(main);
  git(main, 'init', '-q', '-b', 'main');
  git(main, 'config', 'user.name', 'Fixture Author');
  git(main, 'config', 'user.email', 'author@fixture.test');
  write(main, 'README.md', '# Fixture\n');
  write(main, 'src/app.txt', 'one\ntwo\nthree\n');
  write(main, 'old name.txt', 'rename me\n');
  git(main, 'add', '-A');
  git(main, 'commit', '-q', '-m', 'Initial commit');
  write(main, 'src/app.txt', 'one\ntwo\nthree\nfour\n');
  git(main, 'commit', '-q', '-am', 'Add four');
  git(main, 'checkout', '-q', '-b', 'feature/login');
  write(main, 'login.txt', 'login\n');
  git(main, 'add', 'login.txt');
  git(main, 'commit', '-q', '-m', 'Add login');
  git(main, 'checkout', '-q', 'main');
  // A second author, tags (lightweight and annotated), a branch Git records as "Created from main",
  // remotes (one with credentials, to be redacted) and an upstream that main is ahead of.
  write(main, 'docs.txt', 'docs\n');
  git(main, 'add', 'docs.txt');
  git(main, 'commit', '-q', '-m', 'Add docs', '--author', 'Second Person <second@fixture.test>');
  git(main, 'merge', '-q', '--no-ff', '-m', "Merge branch 'feature/login'", 'feature/login');
  git(main, 'tag', 'v0.1', 'HEAD~2');
  git(main, 'tag', '-a', 'v1.0', '-m', 'Release one');
  git(main, 'branch', 'hotfix', 'main');
  git(main, 'remote', 'add', 'origin', 'https://user:secret@example.com/team/app.git');
  git(main, 'remote', 'add', 'upstream', 'git@github.com:octo/app.git');
  git(main, 'update-ref', 'refs/remotes/origin/main', 'HEAD~1');
  git(main, 'symbolic-ref', 'refs/remotes/origin/HEAD', 'refs/remotes/origin/main');
  git(main, 'update-ref', 'refs/remotes/upstream/feature/login', 'feature/login');
  git(main, 'branch', '-q', '-u', 'origin/main');
  // Code for the code browser: languages, a binary file, a vendored file; a linked worktree.
  write(main, 'src/main.ts', 'export const answer = 42;\n// TODO: login\n');
  write(main, 'vendor/lib.js', 'var vendored = 1;\n');
  fs.writeFileSync(path.join(main, 'logo.bin'), Buffer.from([0x89, 0x50, 0x4e, 0x47, 0, 1, 2, 3, 0, 255]));
  git(main, 'add', '-A');
  git(main, 'commit', '-q', '-m', 'Add code');
  git(main, 'worktree', 'add', '-q', path.join(repos, 'main-wt'), 'hotfix');
  write(main, 'README.md', '# Fixture\n\nStashed line\n');
  git(main, 'stash', 'push', '-q', '-m', 'work in progress');
  write(main, 'src/app.txt', 'one\nTWO\nthree\nfour\n');
  write(main, 'staged.txt', 'staged\n');
  git(main, 'add', 'staged.txt');
  git(main, 'mv', 'old name.txt', 'new name.txt');
  write(main, 'untracked dir/note.md', 'untracked\n');
  fs.writeFileSync(path.join(main, 'untracked dir', 'blob.bin'), Buffer.from([1, 0, 2, 0]));

  // empty: no commits yet, one untracked file.
  const empty = path.join(repos, 'empty');
  fs.mkdirSync(empty);
  git(empty, 'init', '-q', '-b', 'trunk');
  write(empty, 'draft.txt', 'draft\n');

  // plain: a folder that is not a repository; broken: a .git file pointing nowhere.
  // (Build outside any other repository, or git finds that one instead.)
  const plain = path.join(repos, 'plain');
  write(plain, 'notes.txt', 'plain\n');
  const broken = path.join(repos, 'broken');
  write(broken, '.git', 'gitdir: nowhere\n');

  const record = (id, name, p) => ({ id, name, path: p, addedAt: '2024-01-01T00:00:00.000Z', settings: { runHooks: false, allowSystemCredentials: false, allowSavedCredentials: false } });
  fs.writeFileSync(
    path.join(userData, 'repositories.json'),
    JSON.stringify(
      {
        version: 1,
        repos: [record(IDS.main, 'main', main), record(IDS.empty, 'empty', empty), record(IDS.missing, 'missing', path.join(repos, 'does-not-exist')), record(IDS.plain, 'plain', plain), record(IDS.broken, 'broken', broken)],
      },
      null,
      2,
    ),
  );
  return { userData, repos };
}

module.exports = { build, IDS };

if (require.main === module) {
  const dir = process.argv[2];
  if (!dir) {
    console.error('usage: node scripts/fixtures.cjs <dir>');
    process.exit(2);
  }
  build(path.resolve(dir));
}
