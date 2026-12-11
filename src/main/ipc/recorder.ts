// Records what the original backend answers, one JSON line per call, so the Rust port can be
// replayed against it (see scripts/gate.cjs). Off unless GB_RECORD_DIR is set.
// Secrets never reach disk: values under secret-looking keys are replaced, and channels that
// carry credentials or live terminal / clipboard data are not recorded at all.
import * as fs from 'node:fs';
import * as path from 'node:path';

const SKIP = /^(accounts|term|ssh|session):|^app:(readClipboard|copyText)$|^gh:(copyToken|token)/;
const SECRET_KEY = /token|password|passphrase|secret|pem|privateKey|credential|otp|^key$|clientSecret/i;
const REDACTED = '<redacted>';

export function redact(value: unknown, depth = 0): unknown {
  if (depth > 40) return REDACTED;
  if (Array.isArray(value)) return value.map((v) => redact(v, depth + 1));
  if (value && typeof value === 'object') {
    const out: Record<string, unknown> = {};
    for (const [k, v] of Object.entries(value)) out[k] = SECRET_KEY.test(k) && v != null && v !== false ? REDACTED : redact(v, depth + 1);
    return out;
  }
  // Token-shaped strings anywhere (GitHub, GitLab, PEM blocks).
  if (typeof value === 'string' && /(gh[pousr]_[A-Za-z0-9]{20,}|github_pat_\w{20,}|glpat-[\w-]{20,}|-----BEGIN [A-Z ]*PRIVATE KEY-----)/.test(value)) return REDACTED;
  return value;
}

export function recordCase(channel: string, req: unknown, res: unknown): void {
  const dir = process.env.GB_RECORD_DIR;
  if (!dir || SKIP.test(channel)) return;
  try {
    fs.mkdirSync(dir, { recursive: true });
    const line = JSON.stringify({ channel, req: redact(req ?? null), res: redact(res) });
    fs.appendFileSync(path.join(dir, `${channel.replace(':', '__')}.jsonl`), line + '\n', 'utf8');
  } catch {
    // Recording must never break the app.
  }
}
