// Values that legitimately differ between two runs, replaced before comparing.
// Mirrored in src-tauri/tests/gate.rs (normalize) — keep both in step.
'use strict';

const ISO_TIME = /\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(\.\d+)?(Z|[+-]\d{2}:\d{2})/g;
const TEMP_DIR = /gb-record-[A-Za-z0-9]+/g;

function normalize(v) {
  if (Array.isArray(v)) return v.map(normalize);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, normalize(x)]));
  if (typeof v === 'string') return v.replace(ISO_TIME, '<time>').replace(TEMP_DIR, '<tmp>');
  return v;
}

module.exports = { normalize };
