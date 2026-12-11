// Loaded only when GB_RECORD_UNITS is set: every importer of these modules gets a recording wrapper.
import { vi } from 'vitest';

vi.mock('../../src/main/git/parsers', async (importOriginal) => {
  const { wrapModule } = await import('./unitRecorder');
  return wrapModule('parsers', await importOriginal<Record<string, unknown>>());
});
