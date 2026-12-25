import type { PrFile } from '../src/shared/github';
import { diffs } from './git';

/** The files of the sample pull request. */
export const prFiles: PrFile[] = [
  { path: 'src/login/LoginForm.tsx', previousPath: null, status: 'modified', additions: 3, deletions: 1, binary: false, tooLarge: false, diff: diffs[0] },
  { path: 'src/login/login.css', previousPath: null, status: 'added', additions: 2, deletions: 0, binary: false, tooLarge: false, diff: diffs[1] },
];
