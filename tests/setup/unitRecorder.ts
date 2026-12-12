// Records every call to a module's exported functions while the test suite runs, so a Rust
// port can be replayed against what the original really did (scripts/record-units.cjs).
// Only active when GB_RECORD_UNITS is set (see vitest.config.ts).
import * as fs from 'node:fs';
import * as path from 'node:path';

const MAX_LINE = 256 * 1024;

/** JSON-safe encoding of argument types JSON cannot carry; the Rust side decodes the same tags. */
function encode(v: unknown): unknown {
  if (v instanceof Set) return { __set: [...v].map(encode) };
  if (v instanceof Uint8Array) return { __bytes: Buffer.from(v).toString('base64') };
  if (Array.isArray(v)) return v.map(encode);
  if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, encode(x)]));
  return v;
}

/** Records calls of the named methods of a class (patched on its prototype, so `this` calls count too). */
export function wrapMethods(unit: string, proto: Record<string, unknown>, names: string[]): void {
  const dir = process.env.GB_RECORD_UNITS;
  if (!dir) return;
  const write = writer(dir, unit);
  for (const name of names) {
    const fn = proto[name] as (...a: unknown[]) => unknown;
    proto[name] = function (this: unknown, ...args: unknown[]) {
      const encoded = args.map((a) => encode(a === undefined ? null : a));
      try {
        const ret = fn.apply(this, args);
        write({ fn: name, args: encoded, ret: encode(ret) });
        return ret;
      } catch (err) {
        write({ fn: name, args: encoded, throws: err instanceof Error ? err.name : 'Error' });
        throw err;
      }
    };
  }
}

function writer(dir: string, unit: string): (rec: object) => void {
  fs.mkdirSync(dir, { recursive: true });
  const file = path.join(dir, `${unit}.${process.pid}.jsonl`);
  const seen = new Set<string>();
  return (rec: object) => {
    const line = JSON.stringify(rec);
    if (line.length > MAX_LINE || seen.has(line)) return;
    seen.add(line);
    fs.appendFileSync(file, line + '\n');
  };
}

export function wrapModule<T extends Record<string, unknown>>(unit: string, mod: T): T {
  const dir = process.env.GB_RECORD_UNITS;
  if (!dir) return mod;
  fs.mkdirSync(dir, { recursive: true });
  const file = path.join(dir, `${unit}.${process.pid}.jsonl`);
  const seen = new Set<string>();
  const write = (rec: object) => {
    const line = JSON.stringify(rec);
    if (line.length > MAX_LINE || seen.has(line)) return;
    seen.add(line);
    fs.appendFileSync(file, line + '\n');
  };
  const out: Record<string, unknown> = {};
  for (const [name, value] of Object.entries(mod)) {
    if (typeof value !== 'function') {
      out[name] = value;
      continue;
    }
    const fn = value as (...a: unknown[]) => unknown;
    out[name] = (...args: unknown[]) => {
      const encoded = args.map((a) => encode(a === undefined ? null : a));
      try {
        const ret = fn(...args);
        write({ fn: name, args: encoded, ret: encode(ret) });
        return ret;
      } catch (err) {
        write({ fn: name, args: encoded, throws: err instanceof Error ? err.name : 'Error' });
        throw err;
      }
    };
  }
  return out as T;
}
