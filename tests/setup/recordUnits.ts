// Loaded only when GB_RECORD_UNITS is set: every importer of these modules gets a recording wrapper.
import { vi } from 'vitest';

vi.mock('../../src/main/git/parsers', async (importOriginal) => {
  const { wrapModule } = await import('./unitRecorder');
  return wrapModule('parsers', await importOriginal<Record<string, unknown>>());
});

vi.mock('../../src/main/git/pushRules', async (importOriginal) => {
  const { wrapModule } = await import('./unitRecorder');
  return wrapModule('pushRules', await importOriginal<Record<string, unknown>>());
});

vi.mock('../../src/main/security/SecurityScanner', async (importOriginal) => {
  const { wrapMethods } = await import('./unitRecorder');
  const mod = await importOriginal<{ SecurityScanner: { prototype: Record<string, unknown> } }>();
  wrapMethods('securityScanner', mod.SecurityScanner.prototype, ['scanPath', 'scanLines', 'scanFile', 'scanDiff', 'generateSecurityReport']);
  return mod;
});
