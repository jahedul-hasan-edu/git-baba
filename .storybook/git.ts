import type { BranchChanges, CommitDetails, CommitStatFile, FileDiff, GraphCommit } from '../src/shared/types';
import { hoursAgo } from './backend';

const octo = { author: 'Octo Dev', email: 'octo@example.com' };
const sam = { author: 'Sam Lee', email: 'sam@example.com' };

/** The history of the sample repository, newest first. */
export const commits: GraphCommit[] = [
  { hash: '4f2a91c07be1', shortHash: '4f2a91c', parents: ['7de01b2c4a10'], subject: 'Validate the email field', date: hoursAgo(2), refs: ['HEAD', 'feature/login-form', 'origin/feature/login-form'], ...octo },
  { hash: '7de01b2c4a10', shortHash: '7de01b2', parents: ['81bd0e3c07be'], subject: 'Add the login form', date: hoursAgo(6), refs: [], ...sam },
  { hash: '81bd0e3c07be', shortHash: '81bd0e3', parents: [], subject: 'Release 2.3', date: hoursAgo(30), refs: ['main', 'origin/main', 'tag: v2.3.0'], ...octo },
];

const formDiff: FileDiff = {
  oldPath: 'src/login/LoginForm.tsx',
  newPath: 'src/login/LoginForm.tsx',
  status: 'modified',
  binary: false,
  additions: 3,
  deletions: 1,
  hunks: [
    {
      header: '@@ -12,5 +12,7 @@ export function LoginForm()',
      oldStart: 12,
      oldLines: 5,
      newStart: 12,
      newLines: 7,
      lines: [
        { type: 'context', content: '  const [email, setEmail] = useState("");', oldLine: 12, newLine: 12 },
        { type: 'del', content: '  const ready = email !== "";', oldLine: 13 },
        { type: 'add', content: '  const valid = /^\\S+@\\S+$/.test(email);', newLine: 13 },
        { type: 'add', content: '  const ready = valid && password !== "";', newLine: 14 },
        { type: 'add', content: '', newLine: 15 },
        { type: 'context', content: '  return (', oldLine: 14, newLine: 16 },
      ],
    },
  ],
};

const styleDiff: FileDiff = {
  oldPath: 'src/login/login.css',
  newPath: 'src/login/login.css',
  status: 'added',
  binary: false,
  additions: 2,
  deletions: 0,
  hunks: [
    {
      header: '@@ -0,0 +1,2 @@',
      oldStart: 0,
      oldLines: 0,
      newStart: 1,
      newLines: 2,
      lines: [
        { type: 'add', content: '.login { display: grid; }', newLine: 1 },
        { type: 'add', content: '.login input { width: 100%; }', newLine: 2 },
      ],
    },
  ],
};

export const diffs: FileDiff[] = [formDiff, styleDiff];

export const files: CommitStatFile[] = [
  { path: 'src/login/LoginForm.tsx', status: 'modified', additions: 3, deletions: 1, binary: false },
  { path: 'src/login/login.css', status: 'added', additions: 2, deletions: 0, binary: false },
  { path: 'assets/logo.png', status: 'modified', additions: 0, deletions: 0, binary: true },
];

/** The newest commit, with its files. */
export const commit: CommitDetails = { ...commits[0], body: 'An address without an @ is refused before the form is sent.', committer: octo.author, committerDate: hoursAgo(2), files, diffs, additions: 5, deletions: 1, isMerge: false };

/** What feature/login-form adds to main. */
export const branchChanges: BranchChanges = { branch: 'feature/login-form', base: 'main', mergeBase: commits[2].hash, ahead: 2, behind: 0, commits: commits.slice(0, 2), files, additions: 5, deletions: 1, diffs };
