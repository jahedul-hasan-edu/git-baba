// Hand-written inputs for the Rust port of src/main/git/parsers.ts: edge cases the rest of the
// suite does not reach. Run normally they only check nothing throws; under `npm run record:units`
// every call here becomes a case the Rust port must match exactly.
import { describe, expect, it } from 'vitest';
import * as p from '../src/main/git/parsers';

const US = '\x1f';
const RS = '\x1e';

describe('parser edge cases (recorded for the Rust port)', () => {
  it('status v2: renames, conflicts, gone upstream, odd paths', () => {
    const out = [
      '# branch.oid (initial)',
      '# branch.head (detached)',
      '# branch.upstream origin/x',
      '1 .M N... 100644 100644 100644 abc abc dir with spaces/file.txt',
      '1 A. N... 000000 100644 100644 000 abc új fájl.md',
      '2 R. N... 100644 100644 100644 abc abc R100 new name.txt',
      'old name.txt',
      'u UU N... 100644 100644 100644 100644 a b c conflicted 😀.txt',
      '? untracked\tfile',
      '1',
      '#x',
      '',
    ].join('\0');
    expect(() => p.parseStatusV2(out)).not.toThrow();
    p.parseStatusV2('# branch.head main\0# branch.upstream origin/main\0# branch.ab +3 -12\0');
    p.parseStatusV2('2 RM N... 100644 100644 100644 a b R90 only-path');
    p.parseStatusV2('');
  });

  it('unquoteGitPath: escapes, octal, unicode', () => {
    for (const s of ['"a\\tb"', '"\\303\\251t\\303\\251"', '"q\\"x\\\\y"', '"\\1a"', '"\\777"', '"😀\\n"', '"\\z"', '"', 'plain', '""', '"\\a\\b\\f\\v\\r"']) p.unquoteGitPath(s);
  });

  it('unified diff: renames, modes, binary, CRLF, no-newline, truncation', () => {
    const diff = [
      'diff --git a/old.txt b/new.txt',
      'similarity index 90%',
      'rename from old.txt',
      'rename to new.txt',
      '--- a/old.txt',
      '+++ b/new.txt',
      '@@ -1,3 +1,3 @@ fn ctx',
      ' same\r',
      '-gone',
      '+came\r',
      '\\ No newline at end of file',
      ' --- not a header',
      'diff --git "a/tab\\there" "b/tab\\there"',
      'new file mode 100644',
      '--- /dev/null',
      '+++ "b/tab\\there"',
      '@@ -0,0 +1 @@',
      '+x',
      'diff --git a/bin.png b/bin.png',
      'Binary files a/bin.png and b/bin.png differ',
      'diff --git a/m b/m',
      'old mode 100644',
      'new mode 100755',
      'diff --git a/c b/d',
      'similarity index x',
      'copy from c',
      'copy to d',
      'diff --git a/gone b/gone',
      'deleted file mode 100644',
      '--- a/gone',
      '+++ /dev/null',
      '@@ -1,2 +0,0 @@',
      '-a',
      '-b',
      '',
    ].join('\n');
    p.parseUnifiedDiff(diff);
    p.parseUnifiedDiff(diff, { maxLinesPerFile: 2 });
    p.parseUnifiedDiff('garbage\n@@ -1 +1 @@\n+x');
    p.parseUnifiedDiff('');
  });

  it('synthesized diffs and binary sniffing', () => {
    p.synthesizeAddedDiff('a.txt', 'one\r\ntwo\n', false);
    p.synthesizeAddedDiff('a.txt', 'no newline', false);
    p.synthesizeAddedDiff('a.txt', '', false);
    p.synthesizeAddedDiff('a.bin', 'x', true);
    p.looksBinary(Buffer.from('text only'));
    p.looksBinary(Buffer.from([1, 2, 0, 3]));
    p.looksBinary(Buffer.alloc(0));
  });

  it('log, graph, branches, stash', () => {
    p.parseGraphLog(`h1${US}s1${US}p1 p2${US}Ann${US}a@x${US}2024-01-01T00:00:00Z${US}subj${US}HEAD -> main, origin/main, tag: v1${RS}\n h2${US}s2${US}${US}B${US}b@x${US}d${US}${US}${RS}h3${US}s3`);
    p.parseLog(`h1${US}s1${US}Ann${US}a@x${US}d${US}subject${RS}\nh2${US}s2${RS}  ${RS}`);
    p.parseBranches(
      [
        `refs/heads/main${US}*${US}oid1${US}origin/main${US}ahead 2, behind 5${US}msg${US}2024-01-01T00:00:00+06:00`,
        `refs/remotes/origin/HEAD${US} ${US}x${US}${US}${US}${US}`,
        `refs/remotes/origin/feature/x${US} ${US}oid2${US}${US}${US}${US}`,
        `refs/heads/gone${US} ${US}oid3${US}origin/gone${US}gone${US}s${US}`,
        `refs/heads/short`,
      ].join(RS) + RS,
    );
    p.parseStashList(`stash@{0}${US}WIP on main: abc msg${US}more\nstash@{1}\n\n`);
  });

  it('reflog, origin inference, name-status, counting', () => {
    for (const s of ['branch: Created from main', 'branch: Created from refs/remotes/origin/dev', 'branch: Created from HEAD', ' branch: Created from x \n', 'commit: x', '']) p.parseReflogOrigin(s);
    const locals = new Set(['main', 'feature', 'dev']);
    p.inferOrigin('feature', ['HEAD -> feature', 'origin/feature', 'origin/main, main', 'dev'], locals);
    p.inferOrigin('feature', ['origin/release, origin/dev'], locals);
    p.inferOrigin('feature', ['tag: v1, other'], new Set());
    p.inferOrigin('feature', [], locals);
    p.parseNameStatus('M\0a.txt\0R087\0old\0new\0C\0src\0dst\0A\0b\0D\0c\0T\0d\0X\0e\0R100\0only');
    p.parseNameStatus('M');
    p.mergeNumstat('3\t1\ta.txt\0-\t-\tbin.png\0' + '2\t0\t\0old\0new\0', 'M\0a.txt\0M\0bin.png\0R100\0old\0new\0A\0untracked');
    p.mergeNumstat('', 'D\0x');
    p.countChanges([
      [
        { path: 'a', kind: 'modified', area: 'staged' },
        { path: 'b', kind: 'added', area: 'staged' },
      ],
      [{ path: 'a', kind: 'modified', area: 'unstaged' }],
      [],
    ]);
    p.countChanges([]);
  });

  it('name-rev, merge subjects, ls-tree, grep', () => {
    for (const n of ['main~3^2~1', 'remotes/origin/dev~2', 'tags/v1.0^0', 'feature^2', 'undefined', '', '  main  ', '~1']) p.parseNameRev(n);
    for (const s of [
      'Merge pull request #12 from octo/feature/login',
      "Merge branch 'hotfix' into main",
      "Merge remote-tracking branch 'origin/dev'",
      'Merge branch "quoted"',
      'Merge pull request #1 from a b/x',
      'Normal commit',
    ])
      p.branchFromMergeSubject(s);
    const tree = [
      '100644 blob aaa      12\tzeta.txt',
      '040000 tree bbb       -\tsrc',
      '160000 commit ccc       -\tvendor',
      '120000 blob ddd       7\tlink',
      '100644 blob eee       5\tAlpha.md',
      '100644 blob fff       5\t_config.yml',
      '100644 blob ggg       5\t-dash',
      '100644 blob hhh       5\t.gitignore',
      '100644 blob iii       5\t10.txt',
      '100644 blob jjj       5\t9.txt',
      '100644 blob kkk       5\télan',
      '100644 blob lll       5\tEagle',
      '040000 tree mmm       -\tDocs',
      'notab',
      '',
    ].join('\0');
    p.parseLsTree(tree, '');
    p.parseLsTree(tree, 'a/b//');
    const oid = 'a'.repeat(40);
    const grep = [`${oid}:src/a.ts\x0012\x00const x = 1`, `${oid}:b.ts\x000\x00zero`, `c.ts\x00x\x00text\x00with nul`, `short`, `${oid}:long.ts\x003\x00${'é😀'.repeat(300)}`, ''].join('\n');
    p.parseGrep(grep, 100);
    p.parseGrep(grep, 2);
    p.parseGrep('', 5);
  });
});
