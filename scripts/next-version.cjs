// node scripts/next-version.cjs [patch|minor|major] — prints the version the next release gets.
// While the version in package.json has no tag it is released as it is (the first one: 1.0.0).
// Numbers older releases already used (v1.0.3 … v4.0.2) are skipped.
'use strict';
const { execFileSync } = require('node:child_process');

function nextVersion(current, tags, bump = 'patch') {
  const used = new Set(tags);
  const free = (v) => !used.has(`v${v.join('.')}`);
  const v = current.split('.').map(Number);
  if (bump === 'patch' && free(v)) return current;
  const [major, minor, patch] = v;
  const next = { major: [major + 1, 0, 0], minor: [major, minor + 1, 0], patch: [major, minor, patch + 1] }[bump];
  if (!next) throw new Error(`unknown bump: ${bump}`);
  while (!free(next)) next[2] += 1;
  return next.join('.');
}

module.exports = { nextVersion };

if (require.main === module) {
  const tags = execFileSync('git', ['tag', '--list', 'v*'], { encoding: 'utf8' }).split(/\r?\n/).filter(Boolean);
  console.log(nextVersion(require('../package.json').version, tags, process.argv[2] || 'patch'));
}
