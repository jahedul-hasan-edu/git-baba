// Values that legitimately differ between two runs, replaced before comparing.
// Mirrored in src-tauri/tests/gate.rs (normalize) — keep both in step.
'use strict';

const ISO_TIME = /\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:\d{2})/g;
const TEMP_DIR = /gb-record-[A-Za-z0-9]+/g;
// git's transfer speed in progress output ("294 bytes | 147.00 KiB/s") depends on load.
const RATE = /\d+(?:\.\d+)? (?:bytes|KiB|MiB|GiB)\/s/g;
// Backup refs named after the time: refs/gitbaba/backups/reset-<yyyyMMddHHmmss>, refs/gitbaba/backup/<branch>/<ms>.
const BACKUP_STAMP = /(refs\/gitbaba\/backups\/(?:reset|rebase)-)\d{14}/g;
const BACKUP_MS = /(refs\/gitbaba\/backup\/[A-Za-z0-9._-]+\/)\d{10,}/g;
// Backup folder stamps: toISOString() with ':' and '.' replaced by '-'.
const STAMP = /\d{4}-\d{2}-\d{2}T\d{2}-\d{2}-\d{2}-\d{3}Z/g;

/** `roots`: folders (the fixtures) whose path, in either slash style, becomes "<fixtures>". */
function normalize(v, roots = []) {
  if (Array.isArray(v)) return v.map((x) => normalize(x, roots));
  // Keys sorted: key order may follow which concurrent step finished first.
  // A review's one-time id and a vault handle are random.
  if (v && typeof v === 'object')
    return Object.fromEntries(
      Object.entries(v)
        .sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0))
        .map(([k, x]) => [k, (k === 'confirmationId' || k === 'reviewId' || k === 'handle') && typeof x === 'string' ? '<id>' : normalize(x, roots)]),
    );
  if (typeof v === 'string') {
    let s = v;
    for (const r of roots) for (const form of new Set([r, r.replace(/\\/g, '/')])) s = s.split(form).join('<fixtures>');
    return s.replace(ISO_TIME, '<time>').replace(STAMP, '<time>').replace(TEMP_DIR, '<tmp>').replace(RATE, '<rate>').replace(BACKUP_STAMP, '$1<stamp>').replace(BACKUP_MS, '$1<stamp>');
  }
  return v;
}

module.exports = { normalize };
