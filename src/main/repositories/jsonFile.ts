import * as fs from 'node:fs';
import * as path from 'node:path';

/** Atomic JSON read/write helper (write to temp file, then rename). */
export function readJson<T>(file: string, fallback: T): T {
  try {
    return JSON.parse(fs.readFileSync(file, 'utf8')) as T;
  } catch {
    return fallback;
  }
}

export function writeJson(file: string, value: unknown, mode = 0o600): void {
  fs.mkdirSync(path.dirname(file), { recursive: true });
  const tmp = `${file}.${process.pid}.tmp`;
  fs.writeFileSync(tmp, JSON.stringify(value, null, 2), { encoding: 'utf8', mode });
  fs.renameSync(tmp, file);
}

/**
 * A file's change stamp (modification time and size). Stores compare it before each use and reload when
 * another process (the Rust front door) wrote the file, so both can keep it without overwriting each other.
 */
export function fileStamp(file: string): string {
  try {
    const s = fs.statSync(file);
    return `${s.mtimeMs}:${s.size}`;
  } catch {
    return 'none';
  }
}
